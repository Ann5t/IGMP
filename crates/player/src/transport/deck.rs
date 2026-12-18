use crate::{
    Error, Result,
    library::Profile,
    output::{BLOCK, OpenDevice, Pipe, RATE},
    session::Session,
};
use std::time::{Duration, Instant};

pub(super) struct Deck {
    pub session: Session,
    pipe: Option<Pipe>,
    idle: Option<Instant>,
    last_ack: Instant,
    last_frames: u64,
    frames: u64,
    missed: u64,
    underruns: u64,
    priority_denied: u64,
    paused: bool,
}
impl Deck {
    pub fn new(session: Session) -> Self {
        Self {
            session,
            pipe: None,
            idle: None,
            last_ack: Instant::now(),
            last_frames: 0,
            frames: 0,
            missed: 0,
            underruns: 0,
            priority_denied: 0,
            paused: false,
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
    pub fn waiting(&self) -> bool {
        !self.session.music_active()
    }
    pub fn volume(&self, v: u8) {
        if let Some(p) = &self.pipe {
            p.volume(v)
        }
    }
    pub fn flush(&mut self) {
        if let Some(p) = self.pipe.take() {
            self.frames += p.consumed();
            self.missed += p.missing();
            self.underruns += p.underruns();
            self.priority_denied += p.priority_denied();
        }
        self.idle = None;
        self.last_frames = 0;
    }
    pub fn pause(&mut self) -> Result<()> {
        self.paused = true;
        self.idle = None;
        if let Some(p) = &self.pipe {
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
    /// Returns the next alarm. Data completion, device errors and commands
    /// independently wake the thread. No heartbeat is used in silent gaps.
    pub fn pump(&mut self, open: &mut OpenDevice, volume: u8) -> Result<Option<Duration>> {
        if self.paused {
            return Ok(None);
        }
        self.update_clock()?;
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
        if self.session.idle_frames() == Some(0) {
            self.idle = None;
            let mut start = None;
            let p = self.pipe.get_or_insert_with(|| {
                let (pipe, reader) = Pipe::new(volume);
                start = Some(reader);
                pipe
            });
            p.drained(false);
            for _ in 0..4 {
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
            if let Some(reader) = start
                && p.queued() > 0
            {
                p.attach(open(reader)?);
                self.last_ack = Instant::now();
                self.last_frames = 0;
            }
        }
        if let Some(p) = self.pipe.as_ref()
            && p.queued() > 0
        {
            return Ok(Some(Duration::from_secs(5)));
        }
        if self.pipe.is_some() {
            self.flush();
        }
        if self.session.idle_frames() == Some(0) {
            return Ok(Some(Duration::ZERO));
        }
        self.idle.get_or_insert_with(Instant::now);
        Ok(self.session.idle_frames().map(duration))
    }
}
fn duration(frames: u64) -> Duration {
    Duration::from_nanos(
        (u128::from(frames) * 1_000_000_000 / u128::from(RATE)).min(u128::from(u64::MAX)) as u64,
    )
}
