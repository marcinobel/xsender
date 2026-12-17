//! Position trust, one rule (owner decision 2026-12-16, hazards H70, H81):
//! after an alarm that may lose position the window holds back every move
//! that goes sideways – its own buttons, keys and menus and the agent Allow
//! box – until a full homing or "I checked – run anyway". Z moves, jogs and
//! homing stay open: they are the way out. Window only; the daemon keeps its
//! own rules (H4).

use super::{gate, App};
use gate::Gate;
use serde_json::Value;
use xsender_core::codes::loses_position;
use xsender_core::state::{ConnState, MachineState};

/// Why a go-to that moves sideways waits on a machine with homing
/// switches that has not homed: the daemon cannot lift to a safe height
/// first, so it refuses (hazard H4).
pub(super) const HOME_TO_LIFT: &str = "Home the machine first: xsender lifts to a safe height before it moves sideways";
/// Why a machine position (Park, a corner, the tool sensor) waits.
pub(super) const HOME_FOR_PLACE: &str = "Home the machine first";

/// The "position not trusted" mark and how it clears. Set by an alarm that
/// may lose position (`codes::loses_position`): a rise in the daemon's
/// count of such alarms (`MachineState::position_alarms`, which also sees
/// an alarm the board unlocks by itself before any frame shows it), or a
/// frame in the Alarm state with such a code (a window that opens on a
/// locked machine). Cleared only by a rise in the daemon's count of full
/// homings seen on one link (`MachineState::full_homings`), or by the
/// person ("I checked – run anyway"). A single-axis homing, the Home state
/// or the homed flag alone never clear it. A lost link keeps the mark and
/// forgets the counts: a new link may start from any number.
#[derive(Clone, Debug, Default)]
pub(super) struct PositionTrust {
    /// The alarm that may have lost the position.
    mark: Option<u32>,
    /// The count of full homings seen last on this link.
    homings_seen: Option<u64>,
    /// The count of alarms that may lose position seen last on this link.
    alarms_seen: Option<u64>,
    /// A homing cleared the mark in a frame that still showed the Alarm
    /// from before it (a silent board homes straight from Alarm): its count
    /// of interruptions. Frames with that count show the same old alarm,
    /// not a new one, until the state leaves Alarm.
    homed_in_alarm: Option<u64>,
}

impl PositionTrust {
    /// Follows one frame's machine state. A homing is looked at first, so
    /// the alarm it ends cannot set the mark again in the same frame.
    pub(super) fn track(&mut self, m: Option<&MachineState>) {
        let Some(m) = m else {
            // No daemon: the next one counts interruptions afresh.
            self.homed_in_alarm = None;
            return;
        };
        if m.connection.state != ConnState::Connected {
            self.homings_seen = None;
            self.alarms_seen = None;
            // A new link (or daemon) counts interruptions afresh: an old
            // number must not hide its alarms.
            self.homed_in_alarm = None;
            return;
        }
        let in_alarm = m.status.state == "Alarm";
        let homings_before = self.homings_seen.replace(m.full_homings);
        if homings_before.is_some_and(|b| m.full_homings > b) {
            self.mark = None;
            self.homed_in_alarm = in_alarm.then_some(m.interruptions);
        } else if !in_alarm {
            self.homed_in_alarm = None;
        }
        let alarms_before = self.alarms_seen.replace(m.position_alarms.count);
        if alarms_before.is_some_and(|b| m.position_alarms.count > b)
            && let Some(code) = m.position_alarms.last
        {
            self.mark = Some(code);
        }
        if in_alarm
            && self.homed_in_alarm != Some(m.interruptions)
            && let Some(code) = m.alarm.as_ref().map(|a| a.code).filter(|c| loses_position(*c))
        {
            self.mark = Some(code);
        }
    }

    /// The alarm behind the mark, while it is on.
    pub(super) fn alarm(&self) -> Option<u32> {
        self.mark
    }

    /// "I checked – run anyway": the person vouches for the position.
    pub(super) fn checked(&mut self) {
        self.mark = None;
    }

    /// Open, or closed with the alarm while the mark is on.
    pub(super) fn gate(&self) -> Gate {
        match self.mark {
            Some(code) => Gate::closed(format!("Home first: the position may be wrong after alarm {code}")),
            None => Gate::open(),
        }
    }
}

/// An axis a go-to can name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Axis {
    X,
    Y,
    Z,
    A,
}

impl Axis {
    /// "X", "Y", "Z" or "A" (any case); `None` for anything else.
    pub(super) fn from_letter(s: &str) -> Option<Axis> {
        match s.to_ascii_uppercase().as_str() {
            "X" => Some(Axis::X),
            "Y" => Some(Axis::Y),
            "Z" => Some(Axis::Z),
            "A" => Some(Axis::A),
            _ => None,
        }
    }
}

/// A move the window or an agent asks for, by what it needs to be safe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Move {
    /// A job run (from any line).
    Run,
    /// A go-to that moves X and Y: Go to XY0, "Go to start", the typed Go
    /// to with X or Y.
    GotoXY,
    /// Go to zero on one axis.
    GotoAxis(Axis),
    /// A place in machine coordinates: Park, the corners, the tool sensor.
    MachinePosition,
    /// The program's outline, traced at safe height.
    Outline,
    /// Straight up or down.
    ZOnly,
}

impl Move {
    /// The move an agent's `op` with `args` asks for; `None` for anything
    /// that is not one of these (a jog, homing, a setting). `goto_zero`
    /// without axes means XY, as in the daemon.
    pub(super) fn from_op(op: &str, args: &Value) -> Option<Move> {
        let sideways = |xy: bool| if xy { Move::GotoXY } else { Move::ZOnly };
        Some(match op {
            "job_run" => Move::Run,
            "job_outline" => Move::Outline,
            "goto_corner" | "park" | "tool_length_probe" => Move::MachinePosition,
            "goto" => sideways(!args["x"].is_null() || !args["y"].is_null()),
            "goto_zero" => sideways(args["axes"].as_str().unwrap_or("XY").to_uppercase().contains(['X', 'Y'])),
            _ => return None,
        })
    }

    /// The move a tool-change helper step asks of the daemon
    /// (`Service::tc_step`): `manual_location` goes to the change position,
    /// and on the fixed sensor (`on_sensor`) each measuring step first goes
    /// to the sensor – both machine X/Y positions. On a plate the measuring
    /// steps move only Z, and the other steps move nothing: `None`.
    fn from_tc_step(step: &str, on_sensor: bool) -> Option<Move> {
        match step {
            "manual_location" => Some(Move::MachinePosition),
            "probe_initial" | "probe_length" | "probe_new" if on_sensor => Some(Move::MachinePosition),
            _ => None,
        }
    }

    /// Moves X or Y: waits while the position is not trusted.
    fn sideways(self) -> bool {
        match self {
            Move::Run | Move::GotoXY | Move::MachinePosition | Move::Outline => true,
            Move::GotoAxis(a) => matches!(a, Axis::X | Axis::Y),
            Move::ZOnly => false,
        }
    }

    /// A go-to the daemon lifts before: it needs a known safe height.
    fn lifts(self) -> bool {
        match self {
            Move::GotoXY => true,
            Move::GotoAxis(a) => matches!(a, Axis::X | Axis::Y),
            Move::Run | Move::MachinePosition | Move::Outline | Move::ZOnly => false,
        }
    }
}

/// The daemon knows a safe height to lift to: the machine is homed, or it
/// has no homing switches (`$22=0`) and lifts above the work zero (H4).
fn lift_known(m: &MachineState) -> bool {
    m.status.homed || m.setting_f64(22) == Some(0.0)
}

impl App {
    /// The move an agent's `op` with `args` asks for (`Move::from_op`;
    /// `Move::from_tc_step` for `toolchange_step`, which the daemon runs
    /// with the tool-change strategy in its settings).
    pub(super) fn agent_move(&self, op: &str, args: &Value) -> Option<Move> {
        if op != "toolchange_step" {
            return Move::from_op(op, args);
        }
        let cfg = self.cfg();
        // Settings not read yet: the step may go to the sensor.
        let on_sensor = cfg["toolchange"]["strategy"].as_str().is_none_or(|s| s == "fixed_sensor");
        // A request without a step moves nothing: the daemon refuses it.
        Move::from_tc_step(args["step"].as_str().unwrap_or(""), on_sensor)
    }

    /// Follows the mark for this frame (see `PositionTrust`).
    pub(super) fn track_limit(&mut self, m: &Option<MachineState>) {
        self.trust.track(m.as_ref());
    }

    /// The one gate for a move `mv`: a free machine; a trusted position for
    /// anything that goes sideways; a known safe height for a go-to that
    /// lifts; homing for a machine position. The run's own checks (the
    /// program, the fit, the rotary) come on top (`run_gate`).
    pub(super) fn move_gate(&self, m: &MachineState, mv: Move) -> Gate {
        let free = gate::machine_free(m);
        if !free.allowed() {
            return free;
        }
        if mv.sideways() {
            let trust = self.trust.gate();
            if !trust.allowed() {
                return trust;
            }
        }
        if mv.lifts() && !lift_known(m) {
            return Gate::closed(HOME_TO_LIFT);
        }
        if mv == Move::MachinePosition && !m.status.homed {
            return Gate::closed(HOME_FOR_PLACE);
        }
        Gate::open()
    }

    /// `(word, tone)` of the state with the window's own mark: an idle
    /// machine whose position is not trusted reads "Idle · not homed".
    pub(super) fn with_trust(&self, (word, tone): (String, crate::theme::Tone)) -> (String, crate::theme::Tone) {
        if self.trust.alarm().is_some() && word == "Idle" { ("Idle · not homed".into(), crate::theme::Tone::Warn) } else { (word, tone) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A frame of a connected machine in `state`, with the given alarm,
    /// count of interruptions and count of full homings.
    fn frame(state: &str, alarm: Option<u32>, interruptions: u64, homings: u64) -> MachineState {
        let mut m = MachineState::default();
        m.connection.state = ConnState::Connected;
        m.status.state = state.into();
        m.alarm = alarm.map(|code| xsender_core::state::AlarmInfo { code, title: String::new(), help: String::new() });
        m.interruptions = interruptions;
        m.full_homings = homings;
        m
    }

    /// Review of fix round 2: a homing from Alarm on one link must not hide
    /// an alarm on the next link (a new daemon counts interruptions afresh,
    /// so the same number can come back).
    #[test]
    fn a_homing_from_alarm_does_not_hide_an_alarm_on_the_next_link() {
        let mut t = PositionTrust::default();
        t.track(Some(&frame("Alarm", Some(2), 4, 4)));
        t.track(Some(&frame("Alarm", Some(2), 4, 5)));
        assert_eq!(t.alarm(), None, "the homing cleared the mark");
        let mut lost = frame("Alarm", Some(2), 4, 5);
        lost.connection.state = ConnState::Disconnected;
        t.track(Some(&lost));
        t.track(Some(&frame("Alarm", Some(11), 4, 0)));
        assert_eq!(t.alarm(), Some(11), "alarm 11 on the new link sets the mark");
    }

    #[test]
    fn agent_ops_map_to_their_moves() {
        let cases = [
            ("job_run", json!({}), Some(Move::Run)),
            ("job_outline", json!({ "style": "square" }), Some(Move::Outline)),
            ("tool_length_probe", json!({}), Some(Move::MachinePosition)),
            ("park", json!({}), Some(Move::MachinePosition)),
            ("goto_corner", json!({ "corner": "back_left" }), Some(Move::MachinePosition)),
            ("goto", json!({ "x": 1.0 }), Some(Move::GotoXY)),
            ("goto", json!({ "z": 1.0 }), Some(Move::ZOnly)),
            ("goto_zero", json!({}), Some(Move::GotoXY)),
            ("goto_zero", json!({ "axes": "y" }), Some(Move::GotoXY)),
            ("goto_zero", json!({ "axes": "Z" }), Some(Move::ZOnly)),
            ("jog", json!({ "x": 1.0 }), None),
            ("home", json!({}), None),
            ("settings_set", json!({ "key": 13, "value": "0" }), None),
        ];
        for (op, args, want) in cases {
            assert_eq!(Move::from_op(op, &args), want, "{op} {args}");
        }
    }

    #[test]
    fn only_x_and_y_go_sideways() {
        for (mv, sideways) in [(Move::GotoAxis(Axis::X), true), (Move::GotoAxis(Axis::Y), true), (Move::GotoAxis(Axis::Z), false), (Move::GotoAxis(Axis::A), false), (Move::ZOnly, false), (Move::Outline, true)] {
            assert_eq!(mv.sideways(), sideways, "{mv:?}");
        }
    }
}
