//! Decides when a Stop may reset the machine.
//!
//! A reset while the machine moves loses its position (Grbl alarm 3). So a
//! Stop sends a feed hold first and resets only when a status report from after
//! the hold shows the machine at rest.

use std::time::{Duration, Instant};

/// Longest wait for a feed hold to stop the machine before a stop resets
/// anyway. It starts when the board has had the hold, not when Stop is pressed:
/// a slow board may read the hold late and would be reset while moving.
const STOP_RESET_FALLBACK: Duration = Duration::from_secs(10);

/// A stop that waits for the machine to come to rest.
pub struct PendingStop {
    reports: Reports,
    /// Something moved or a job ran: only a reset drops what is left of it.
    needs_reset: bool,
}

enum Reports {
    /// Reports still to come until one shows the machine after the hold: the
    /// ones already asked for may be older than it. This always ends: polls go
    /// on, and a silent board ends in a lost link. It can take as long as the
    /// homing did when a board skipped the polls while it homed; that homing
    /// is over, so the machine is at rest.
    Old(u64),
    /// Reports show the machine after the hold, since this time.
    AfterHold(Instant),
}

/// What the controller knows about the machine now.
pub struct Seen<'a> {
    /// State and substate of the last status report.
    pub state: &'a str,
    pub substate: Option<i32>,
    /// The board is homing for certain.
    pub homing: bool,
    /// Lines without an answer, or not sent yet.
    pub lines_waiting: bool,
    /// A limit alarm (1 or 2) came: classic Grbl is then silent until a reset.
    pub locked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Wait,
    /// Cancel the jog (again): jogs that waited in the board's input start
    /// after the ones the last cancel ended.
    CancelJog,
    /// The machine runs again after the hold: hold it again.
    Hold,
    Reset,
    /// Nothing moves and nothing is on hold: no reset needed.
    Done,
}

/// States in which nothing moves and a feed hold changes nothing.
fn ignores_hold(state: &str) -> bool {
    matches!(state, "Alarm" | "Check" | "Sleep")
}

impl PendingStop {
    /// `open_polls`: status questions without an answer when the hold went out.
    pub fn new(open_polls: u64, job: bool, state: &str) -> Self {
        PendingStop { reports: Reports::Old(open_polls), needs_reset: job || !ignores_hold(state) }
    }

    /// A status report arrived.
    pub fn on_report(&mut self, state: &str, now: Instant) {
        self.needs_reset |= !ignores_hold(state);
        match &mut self.reports {
            Reports::Old(0) => self.reports = Reports::AfterHold(now),
            Reports::Old(n) => *n -= 1,
            Reports::AfterHold(_) => {}
        }
    }

    pub fn next(&self, seen: &Seen, now: Instant) -> Next {
        if seen.homing || seen.locked {
            // Grbl ignores the hold while it homes: only a reset stops the
            // axes. The position is not valid before homing ends, so none is
            // lost. A locked board has stopped, and reports only after a reset.
            return Next::Reset;
        }
        let Reports::AfterHold(since) = self.reports else { return Next::Wait };
        let waited_too_long = now.duration_since(since) > STOP_RESET_FALLBACK;
        match (seen.state, seen.substate) {
            // Idle too: the board can go on hold right after that report.
            ("Idle" | "Tool", _) | ("Hold" | "Door", Some(0)) | ("Door", Some(1)) => Next::Reset,
            (s, _) if ignores_hold(s) => {
                if self.needs_reset || seen.lines_waiting { Next::Reset } else { Next::Done }
            }
            // A board that never reports that it came to rest.
            _ if waited_too_long => Next::Reset,
            ("Jog", _) => Next::CancelJog,
            ("Run", _) => Next::Hold,
            _ => Next::Wait,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(state: &str, substate: Option<i32>) -> Seen<'_> {
        Seen { state, substate, homing: false, lines_waiting: false, locked: false }
    }

    /// A stop asked for in `before`, then one report from after the hold.
    fn after_hold(job: bool, before: &str, state: &str, substate: Option<i32>) -> Next {
        let now = Instant::now();
        let mut stop = PendingStop::new(0, job, before);
        stop.on_report(state, now);
        stop.next(&seen(state, substate), now)
    }

    #[test]
    fn reports_from_before_the_hold_do_not_count() {
        let now = Instant::now();
        let mut stop = PendingStop::new(2, true, "Run");
        let mut next = vec![];
        for _ in 0..3 {
            stop.on_report("Idle", now);
            next.push(stop.next(&seen("Idle", None), now));
        }
        assert_eq!(next, [Next::Wait, Next::Wait, Next::Reset]);
    }

    #[test]
    fn the_reset_waits_for_the_end_of_the_hold() {
        assert_eq!(after_hold(false, "Run", "Hold", Some(1)), Next::Wait);
        assert_eq!(after_hold(false, "Run", "Hold", Some(0)), Next::Reset);
    }

    #[test]
    fn a_hold_is_always_cleared() {
        assert_eq!(after_hold(false, "Idle", "Hold", Some(0)), Next::Reset);
    }

    #[test]
    fn a_state_that_ignores_the_hold_needs_no_reset() {
        for state in ["Alarm", "Check", "Sleep"] {
            assert_eq!(after_hold(false, state, state, None), Next::Done, "{state}");
        }
    }

    /// The board can answer a `?` before it acts on the hold that came with it.
    /// It says Idle and is on hold a moment later.
    #[test]
    fn an_idle_board_may_still_go_on_hold() {
        assert_eq!(after_hold(false, "Idle", "Idle", None), Next::Reset);
    }

    #[test]
    fn a_machine_that_runs_after_the_hold_is_held_again() {
        assert_eq!(after_hold(false, "Run", "Run", None), Next::Hold);
        assert_eq!(after_hold(true, "Run", "Run", None), Next::Hold);
    }

    #[test]
    fn an_open_door_and_a_tool_change_are_at_rest() {
        assert_eq!(after_hold(false, "Door", "Door", Some(0)), Next::Reset);
        assert_eq!(after_hold(false, "Door", "Door", Some(1)), Next::Reset);
        assert_eq!(after_hold(false, "Tool", "Tool", None), Next::Reset);
    }

    #[test]
    fn a_door_that_still_moves_the_tool_is_not_at_rest() {
        assert_eq!(after_hold(false, "Door", "Door", Some(2)), Next::Wait);
        assert_eq!(after_hold(false, "Door", "Door", Some(3)), Next::Wait);
    }

    #[test]
    fn a_locked_board_is_reset_without_a_report() {
        let stop = PendingStop::new(9, false, "Run");
        assert_eq!(stop.next(&Seen { locked: true, ..seen("Run", None) }, Instant::now()), Next::Reset);
    }

    #[test]
    fn a_job_is_always_reset_at_rest() {
        for state in ["Idle", "Alarm", "Check", "Sleep"] {
            assert_eq!(after_hold(true, state, state, None), Next::Reset, "{state}");
        }
    }

    #[test]
    fn a_move_seen_only_in_a_later_report_needs_the_reset() {
        let now = Instant::now();
        let mut stop = PendingStop::new(1, false, "Idle");
        stop.on_report("Jog", now);
        stop.on_report("Alarm", now);
        assert_eq!(stop.next(&seen("Alarm", None), now), Next::Reset);
    }

    #[test]
    fn lines_that_wait_need_the_reset() {
        let now = Instant::now();
        let mut stop = PendingStop::new(0, false, "Alarm");
        stop.on_report("Alarm", now);
        assert_eq!(stop.next(&Seen { lines_waiting: true, ..seen("Alarm", None) }, now), Next::Reset);
    }

    #[test]
    fn homing_is_reset_at_once() {
        let stop = PendingStop::new(9, false, "Idle");
        assert_eq!(stop.next(&Seen { homing: true, ..seen("Idle", None) }, Instant::now()), Next::Reset);
    }

    #[test]
    fn a_jog_is_cancelled_until_it_ends_or_the_fallback_resets() {
        let start = Instant::now();
        let mut stop = PendingStop::new(0, false, "Jog");
        stop.on_report("Jog", start);
        assert_eq!(stop.next(&seen("Jog", None), start), Next::CancelJog);
        stop.on_report("Jog", start + STOP_RESET_FALLBACK);
        assert_eq!(stop.next(&seen("Jog", None), start + STOP_RESET_FALLBACK), Next::CancelJog);
        assert_eq!(stop.next(&seen("Jog", None), start + STOP_RESET_FALLBACK + Duration::from_millis(1)), Next::Reset);
    }
}
