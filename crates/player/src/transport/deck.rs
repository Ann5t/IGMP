use crate::{
    Error, Result,
    library::Profile,
    output::{BLOCK, OpenDevice, Pipe, RATE},
    session::Session,
};
use std::time::{Duration, Instant};

/// Align consecutive rests with the sample timeline. Driver callbacks can
/// arrive a buffer early or late. Re-anchoring on every callback would turn
/// that bounded jitter into unbounded drift across many short sounds.
#[derive(Default)]
struct GapClock(Option<(u64, Instant)>);
impl GapClock {
    fn start(&mut self, frame: u64, observed: Instant) -> Instant {
        let start = self
            .0
            .and_then(|(prev, at)| at.checked_add(duration(frame.checked_sub(prev)?)))
            .filter(|due| {
                // Bound correction to one output queue. A system sleep or a
                // long driver stall starts a new timeline, never a burst of events.
                let skew = observed.max(*due).duration_since(observed.min(*due));
                skew <= duration((BLOCK * crate::output::BUFFERS) as u64)
            })
            .unwrap_or(observed);
        self.0 = Some((frame, start));
        start
    }
}

pub(super) struct Deck {
    pub session: Session,
    pipe: Option<Pipe>,
    idle: Option<Instant>,
    gaps: GapClock,
    last_ack: Instant,
    last_frames: u64,
    frames: u64,
    missed: u64,
    max_callback_frames: usize,
    reported_shortfall: bool,
    underruns: u64,
    priority_denied: u64,
    paused: bool,
    parked: bool,
    pub opens: u64,
    pub resumes: u64,
    pub first_open: Option<Instant>,
    pub open_time: Duration,
    pub resume_time: Duration,
}
impl Deck {
    pub fn new(session: Session) -> Self {
        Self {
            session,
            pipe: None,
            idle: None,
            gaps: GapClock::default(),
            last_ack: Instant::now(),
            last_frames: 0,
            frames: 0,
            missed: 0,
            max_callback_frames: 0,
            reported_shortfall: false,
            underruns: 0,
            priority_denied: 0,
            paused: false,
            parked: false,
            opens: 0,
            resumes: 0,
            first_open: None,
            open_time: Duration::ZERO,
            resume_time: Duration::ZERO,
        }
    }
    pub fn paused(&self) -> bool {
        self.paused
    }
    pub fn pumped(&self) -> bool {
        self.frames() != 0 || self.idle.is_some() && self.session.idle_frames().is_some()
    }
    pub fn frames(&self) -> u64 {
        self.frames + self.pipe.as_ref().map_or(0, Pipe::consumed)
    }
    pub fn underruns(&self) -> u64 {
        self.underruns + self.pipe.as_ref().map_or(0, Pipe::underruns)
    }
    pub fn priority_denied(&self) -> u64 {
        self.priority_denied + self.pipe.as_ref().map_or(0, Pipe::priority_denied)
    }
    pub fn missed(&self) -> u64 {
        self.missed + self.pipe.as_ref().map_or(0, Pipe::missing)
    }
    pub fn max_callback_frames(&self) -> usize {
        self.max_callback_frames
            .max(self.pipe.as_ref().map_or(0, Pipe::max_callback_frames))
    }
    // Sample the existing counter on the owner thread. A struggling device
    // must not cause repeated writes, even across a stream reopen.
    pub fn take_first_shortfall(&mut self) -> Option<u64> {
        if self.reported_shortfall {
            return None;
        }
        let frames = self.missed();
        self.reported_shortfall = frames > 0;
        self.reported_shortfall.then_some(frames)
    }
    pub fn waiting(&self) -> bool {
        !self.session.music_active()
    }
    pub fn volume(&self, v: u8) {
        if let Some(p) = &self.pipe {
            p.volume(v)
        }
    }
    pub fn flush(&mut self) {
        self.release_device();
        self.idle = None;
        self.gaps = GapClock::default();
    }
    fn release_device(&mut self) {
        if let Some(p) = self.pipe.take() {
            self.frames += p.consumed();
            self.missed += p.missing();
            self.max_callback_frames = self.max_callback_frames.max(p.max_callback_frames());
            self.underruns += p.underruns();
            self.priority_denied += p.priority_denied();
        }
        self.parked = false;
        self.last_frames = 0;
    }
    pub fn pause(&mut self) -> Result<()> {
        self.paused = true;
        self.idle = None;
        self.gaps = GapClock::default();
        if self.parked {
            self.release_device();
        } else if let Some(p) = &self.pipe {
            p.pause()?;
        }
        Ok(())
    }
    pub fn resume(&mut self) -> Result<()> {
        if let Some(p) = &self.pipe {
            p.resume()?;
        }
        self.last_ack = Instant::now();
        self.paused = false;
        Ok(())
    }
    pub fn save(&mut self, profile: &mut Profile) -> Result<()> {
        // Stop, exit and handoff can wake a sleeping deck before its next
        // scheduled alarm. Include that rest in both state and diagnostics.
        self.update_clock()?;
        self.session.save(profile)
    }
    pub fn update_clock(&mut self) -> Result<()> {
        if self.paused {
            return Ok(());
        }
        if let Some(start) = self.idle {
            let elapsed = (start.elapsed().as_nanos() * u128::from(RATE) / 1_000_000_000) as u64;
            let gap = self.session.idle_frames().unwrap_or(u64::MAX);
            let advance = elapsed.min(gap);
            if advance > 0 || gap == 0 {
                self.session.advance_silence(advance)?;
                self.idle = Some(start + duration(advance));
            }
        }
        Ok(())
    }
    /// A callback consumes a block just before the device plays it. Give
    /// the backend a short drain window, counted inside the silence. Pause
    /// between nearby sounds, but keep no device for a long or open-ended gap.
    fn rest(&mut self) -> Option<Duration> {
        const DRAIN: Duration = Duration::from_millis(80);
        const REUSE: Duration = Duration::from_secs(8);
        let due = self.session.idle_frames().map(duration);
        if due == Some(Duration::ZERO) {
            return due;
        }
        let start = *self
            .idle
            .get_or_insert_with(|| self.gaps.start(self.session.frame(), Instant::now()));
        let remaining = || due.map(|t| (start + t).saturating_duration_since(Instant::now()));
        if let Some(pipe) = &self.pipe {
            let elapsed = self.last_ack.elapsed();
            let tail = DRAIN.saturating_sub(elapsed);
            if !self.parked && !tail.is_zero() {
                return Some(remaining().unwrap_or(tail).min(tail));
            }
            if remaining().is_some_and(|t| t.saturating_add(elapsed) <= REUSE)
                && (self.parked || pipe.pause().is_ok())
            {
                self.parked = true;
            } else {
                self.release_device();
            }
        }
        remaining()
    }
    /// Returns the next alarm. Data completion, device errors and commands
    /// independently wake the thread. No heartbeat is used in silent gaps.
    pub fn pump(&mut self, open: &mut OpenDevice, volume: u8) -> Result<Option<Duration>> {
        if self.paused {
            return Ok(None);
        }
        self.update_clock()?;
        self.session.recover_preview()?;
        if let Some(p) = self.pipe.as_ref() {
            if p.failed() {
                return Err(Error::Device);
            }
            let frames = p.consumed();
            if frames != self.last_frames {
                self.last_ack = Instant::now();
                self.last_frames = frames;
            } else if p.queued() > 0 && self.last_ack.elapsed() > Duration::from_secs(4) {
                return Err(Error::Device);
            }
        }
        if self.session.idle_frames() != Some(0) {
            // Muting the last effects bus can start a gap between pump calls.
            if let Some(pipe) = &self.pipe {
                pipe.drained(true);
            }
        } else {
            let first_frame = self.session.frame();
            let mut start = None;
            let p = self.pipe.get_or_insert_with(|| {
                let (pipe, reader) = Pipe::new(volume);
                start = Some(reader);
                pipe
            });
            for _ in 0..crate::output::BUFFERS {
                if self.session.idle_frames() != Some(0) {
                    break;
                }
                let Some(mut block) = p.reserve() else { break };
                // Session dispatch bounds events that can occur at the same
                // frame, even when a decoder finishes on a block boundary.
                self.session.render(BLOCK, &mut block)?;
                p.send(block)?;
            }
            p.drained(self.session.idle_frames() != Some(0));
            if p.queued() > 0 {
                self.idle = None;
                if let Some(reader) = start {
                    let start = Instant::now();
                    p.attach(open(reader)?);
                    self.opens += 1;
                    self.open_time += start.elapsed();
                    self.last_ack = Instant::now();
                    self.first_open.get_or_insert(self.last_ack);
                    // A pre-buffered backend may acknowledge several blocks
                    // right away. Count the first gap from stream start too.
                    self.gaps.0.get_or_insert((first_frame, self.last_ack));
                    self.last_frames = 0;
                } else if self.parked {
                    let start = Instant::now();
                    p.resume()?;
                    self.parked = false;
                    self.resumes += 1;
                    self.resume_time += start.elapsed();
                    self.last_ack = Instant::now();
                }
            } else if start.is_some() {
                // A rule can request another wait without producing audio.
                // No device owns this reader, so it cannot be reused.
                self.release_device();
            }
        }
        if let Some(p) = self.pipe.as_ref()
            && p.queued() > 0
        {
            return Ok(Some(Duration::from_secs(5)));
        }
        Ok(self.rest())
    }
}
fn duration(frames: u64) -> Duration {
    Duration::from_nanos(
        (u128::from(frames) * 1_000_000_000 / u128::from(RATE)).min(u128::from(u64::MAX)) as u64,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_the_first_real_shortfall_once_across_reopens() {
        let (_lab, session) = crate::session::handoff_tests::late_track();
        let mut deck = Deck::new(session);
        for expected in [Some(2), None] {
            let (pipe, mut reader) = Pipe::new(100);
            pipe.drained(true);
            deck.pipe = Some(pipe);
            reader.fill(&mut [0.; 4], RATE, 2, |v| v);
            assert_eq!(deck.take_first_shortfall(), None);
            deck.pipe.as_ref().unwrap().drained(false);
            reader.fill(&mut [0.; 4], RATE, 2, |v| v);
            deck.flush();
            assert_eq!(deck.take_first_shortfall(), expected);
            assert_eq!(deck.take_first_shortfall(), None);
        }
        assert_eq!(deck.missed(), 4);
        assert_eq!(deck.max_callback_frames(), 2);
    }

    #[test]
    fn adjacent_gaps_hold_cadence_across_callback_jitter_but_never_catch_up_after_sleep() {
        let t = Instant::now();
        let mut clock = GapClock::default();
        for (ms, observed) in [(0, 0), (500, 472), (1000, 1006), (1500, 1420), (2000, 2090)] {
            let due = clock.start(ms * 48, t + Duration::from_millis(observed));
            assert_eq!(due, t + Duration::from_millis(ms));
        }
        let later = t + Duration::from_secs(660);
        assert_eq!(clock.start(120_000, later), later);
        assert_eq!(
            clock.start(144_000, later + Duration::from_millis(470)),
            later + Duration::from_millis(500)
        );
    }
}
