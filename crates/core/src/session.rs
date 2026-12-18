//! Platform-independent timing. All input times are monotonic milliseconds.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Idle,
    Playing(u8),
    Gap,
    Done,
}
pub struct Session {
    pub phase: Phase,
    pub paused: bool,
    pub generation: u64,
    continuous: bool,
    gap_ms: u64,
    deadline: u64,
    remaining: u64,
    started: u64,
    paused_at: u64,
    previews: u8,
}
impl Session {
    pub fn new(gap_ms: u64) -> Self {
        Self {
            phase: Phase::Idle,
            paused: false,
            generation: 0,
            continuous: false,
            gap_ms,
            deadline: 0,
            remaining: 0,
            started: 0,
            paused_at: 0,
            previews: 0,
        }
    }
    pub fn play(&mut self, now: u64) {
        if self.paused {
            self.paused = false;
            if self.phase == Phase::Gap {
                self.deadline = now.saturating_add(self.remaining);
            } else {
                self.started = self
                    .started
                    .saturating_add(now.saturating_sub(self.paused_at));
            }
        } else if matches!(self.phase, Phase::Idle | Phase::Done) {
            self.generation += 1;
            self.phase = Phase::Playing(1);
        }
    }
    pub fn pause(&mut self, now: u64) {
        if !self.paused && matches!(self.phase, Phase::Gap | Phase::Playing(_)) {
            self.remaining = self.deadline.saturating_sub(now);
            self.paused_at = now;
            self.paused = true;
        }
    }
    pub fn repeat(&mut self, gap: u64) {
        self.continuous = true;
        self.gap_ms = gap;
    }
    pub fn next(&mut self) {
        self.generation += 1;
        // Skip selects a new voice but must never undo a user or route-loss pause.
        self.paused &= self.continuous;
        self.phase = if self.continuous {
            Phase::Playing(1)
        } else if self.phase == Phase::Playing(2) {
            Phase::Done
        } else {
            Phase::Playing(2)
        };
    }
    pub fn wait(&self, now: u64) -> Option<u64> {
        (!self.paused && self.phase == Phase::Gap).then(|| self.deadline.saturating_sub(now))
    }
    pub fn tick(&mut self, now: u64) {
        if self.wait(now) == Some(0) {
            self.next();
        }
    }
    /// Called once after the platform opens a voice. A preview only gets a short
    /// retry while downloading, never indefinitely if the network stalls.
    pub fn output_started(&mut self, now: u64, preview_pending: bool) {
        self.started = now;
        self.previews = if preview_pending {
            self.previews.saturating_add(1)
        } else {
            0
        };
    }
    pub fn complete(
        &mut self,
        generation: u64,
        now: u64,
        rules: Option<crate::music::Rules>,
    ) -> Option<u64> {
        if self.paused || generation != self.generation || !matches!(self.phase, Phase::Playing(_))
        {
            return None;
        }
        let gap = rules.map(|r| {
            if (1..=5).contains(&self.previews) {
                500
            } else {
                r.sample(now.saturating_sub(self.started))
            }
        });
        if let Some(delay) = gap {
            self.repeat(delay);
        }
        self.ended(generation, now);
        gap
    }
    pub(crate) fn ended(&mut self, generation: u64, now: u64) {
        if self.paused || self.generation != generation {
            return;
        }
        match self.phase {
            Phase::Playing(1) => {
                self.phase = Phase::Gap;
                self.deadline = now.saturating_add(self.gap_ms);
            }
            Phase::Playing(2) => self.phase = Phase::Done,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::Rules;
    fn running() -> Session {
        let mut s = Session::new(0);
        s.repeat(0);
        s.play(0);
        s
    }
    #[test]
    fn preview_retry_has_a_budget_and_recovers() {
        let mut s = running();
        for i in 0..300 {
            let t = i * 12000;
            s.output_started(t, true);
            let gap = s
                .complete(s.generation, t + 6000, Some(Rules(110)))
                .unwrap();
            assert_eq!(gap, if i < 5 { 500 } else { 5000 });
            s.tick(t + 6000 + gap);
        }
        s.output_started(4_000_000, false);
        assert_eq!(
            s.complete(s.generation, 4_010_000, Some(Rules(110))),
            Some(5000)
        );
        s.next();
        s.output_started(4_020_000, true);
        assert_eq!(
            s.complete(s.generation, 4_026_000, Some(Rules(110))),
            Some(500)
        );
    }
    #[test]
    fn repeated_pause_excludes_only_paused_time() {
        let mut s = running();
        s.output_started(300, false);
        s.pause(1000);
        s.pause(2000);
        s.play(51000);
        s.play(52000);
        assert_eq!(s.started, 50300);
        assert_eq!(s.complete(1, 53000, Some(Rules(110))), Some(5000));
        s.pause(54000);
        s.play(100000);
        assert_eq!(s.wait(100000), Some(4000));
    }
    #[test]
    fn stale_or_duplicate_end_cannot_change_deadline() {
        let mut s = running();
        s.next();
        assert_eq!(s.complete(1, 100, Some(Rules(110))), None);
        s.output_started(100, false);
        assert_eq!(s.complete(2, 200, Some(Rules(110))), Some(5000));
        assert_eq!(s.complete(2, 500, Some(Rules(108))), None);
        assert_eq!(s.wait(500), Some(4700));
        s.tick(5200);
        s.tick(5200);
        assert_eq!(s.generation, 3);
    }
    #[test]
    fn paused_skip_does_not_restart_music_or_gap() {
        for gap in [false, true] {
            let mut s = running();
            s.repeat(5000);
            if gap {
                s.output_started(0, false);
                s.complete(1, 100, Some(Rules(110)));
            }
            s.pause(200);
            s.next();
            s.tick(90000);
            assert!(s.paused);
            assert_eq!(s.phase, Phase::Playing(1));
            assert_eq!(s.complete(1, 90001, Some(Rules(110))), None);
            s.play(91000);
            assert!(!s.paused);
            assert_eq!(s.generation, 2);
        }
    }
    #[test]
    fn long_running_schedule_across_every_preset() {
        let mut s = running();
        let mut now = 0;
        for index in 0..100_000 {
            let r = Rules((index % 180) as u8);
            s.output_started(now, false);
            now += 180_000;
            let delay = s.complete(s.generation, now, Some(r)).unwrap();
            assert!((1000..=1200000).contains(&delay));
            s.tick(now + delay - 1);
            assert_eq!(s.phase, Phase::Gap);
            now += delay;
            s.tick(now);
            assert_eq!(s.phase, Phase::Playing(1));
        }
        assert_eq!(s.generation, 100_001);
    }
}
