//! Counts the status questions (`?`) the controller has not answered yet, to
//! tell which status reports are older than a command.
//!
//! A board answers in order, but a busy one (homing, for example) gives one
//! answer to many questions. Counting reports alone would then stay wrong for
//! good, so the `ok` of a line corrects it: the board had read every question
//! sent before that line, and has at most one answer left to give for them.
//! Reports nobody asked for (grblHAL `$481`) are not told apart.

#[derive(Default)]
pub struct StatusPolls {
    asked: u64,
    settled: u64,
}

/// The place of a line among the questions: how many were sent before it.
#[derive(Debug, Clone, Copy)]
pub struct PollMark(u64);

impl StatusPolls {
    /// A question was sent.
    pub fn ask(&mut self) {
        self.asked += 1;
    }

    /// A report arrived: it answers the oldest open question.
    pub fn answered(&mut self) {
        self.settled = (self.settled + 1).min(self.asked);
    }

    /// To keep with a line that is sent now.
    pub fn mark(&self) -> PollMark {
        PollMark(self.asked)
    }

    /// The line sent at `mark` got its `ok` or `error`.
    pub fn line_acked(&mut self, mark: PollMark) {
        self.settled = self.settled.max(mark.0.saturating_sub(1));
    }

    /// How many reports may still come for questions sent so far.
    pub fn open(&self) -> u64 {
        self.asked - self.settled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(n: usize) -> StatusPolls {
        let mut p = StatusPolls::default();
        for _ in 0..n {
            p.ask();
        }
        p
    }

    #[test]
    fn each_report_answers_one_question() {
        let mut p = asked(3);
        p.answered();
        assert_eq!(p.open(), 2);
    }

    #[test]
    fn a_report_nobody_asked_for_does_not_count_ahead() {
        let mut p = asked(0);
        p.answered();
        p.ask();
        assert_eq!(p.open(), 1);
    }

    #[test]
    fn an_acked_line_leaves_one_answer_for_the_questions_before_it() {
        let mut p = asked(30);
        let line = p.mark();
        p.ask();
        p.ask();
        p.line_acked(line);
        assert_eq!(p.open(), 3, "one from before the line, two from after it");
    }

    #[test]
    fn an_acked_line_never_reopens_a_question() {
        let mut p = asked(2);
        let line = p.mark();
        p.answered();
        p.answered();
        p.line_acked(line);
        assert_eq!(p.open(), 0);
    }

    #[test]
    fn a_line_before_any_question_settles_nothing() {
        let mut p = asked(0);
        let line = p.mark();
        p.ask();
        p.line_acked(line);
        assert_eq!(p.open(), 1);
    }
}
