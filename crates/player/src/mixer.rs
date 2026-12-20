//! One stereo timeline. Commands are prepared as a transaction, then split
//! a render block at exact frame boundaries. This is never the device callback.
use crate::{
    Error, Result,
    catalog::{Format, Source},
    identifier,
    library::Package,
    media::{Request, Sound, WavePool},
    store::Cancel,
};
use igmp_protocol::{Action, Bus, Mode, Plan, Text};
use std::collections::VecDeque;

mod low_pass;
use low_pass::LowPass;

const MAX_VOICES: usize = 48;
const MAX_MEMORY: usize = 48 * 1024 * 1024;
const MAX_BATCHES: usize = 24;

fn unit(x: f32) -> bool {
    (0.0..=1.).contains(&x)
}
fn level(v: &[f32; 2]) -> bool {
    v.iter().copied().all(unit)
}
fn validate(action: &Action, at: u64, now: u64, rate: u32, pack: &Package) -> Result<()> {
    let lane = match action {
        Action::Cancel { lane } => {
            if at != now {
                return Err(Error::Invalid("deferred cancel"));
            }
            lane
        }
        Action::Stop {
            lane,
            fade_frames,
            curve,
        } => {
            if *fade_frames > rate * 15
                || curve.len() > 256
                || (!curve.is_empty()
                    && (curve.len() < 2
                        || curve[0] != 1.
                        || curve.last() != Some(&0.)
                        || curve.windows(2).any(|v| !unit(v[1]) || v[0] < v[1])))
            {
                return Err(Error::Invalid("release"));
            }
            lane
        }
        Action::Play {
            lane,
            choices,
            speed,
            mode,
            balance,
            motion,
            bed,
            fade_frames,
            offset_frames,
            ..
        } => {
            if choices.is_empty()
                || choices.len() > 256
                || *fade_frames > rate * 15
                || !(0.25..=4.).contains(speed)
                || !level(balance)
                || motion.len() > 256
                || !motion.iter().all(level)
                || *offset_frames > u64::from(rate) * 86400 * 31
            {
                return Err(Error::Invalid("play parameters"));
            }
            for c in choices {
                pack.asset(&c.asset)?;
                if let Some(hz) = c.low_pass_hz
                    && (*mode != Mode::Loop
                        || bed.is_some()
                        || !(80..=10_000).contains(&hz)
                        || !pack.release().declares("low-pass-1"))
                {
                    return Err(Error::Invalid("loop low-pass"));
                }
                if !unit(c.gain)
                    || c.trim.is_some_and(|t| {
                        *mode != Mode::Shot
                            || t.attack_ms > 2000
                            || t.release_ms > 2000
                            || !unit(t.ceiling)
                    })
                {
                    return Err(Error::Invalid("gain"));
                }
            }
            if let Some(b) = bed
                && (*mode != Mode::Loop
                    || b.length == 0
                    || b.length > rate * 20
                    || b.starts.is_empty()
                    || b.starts.len() > 256
                    || b.starts.iter().any(|t| *t >= b.length)
                    || b.join > b.length / 3
                    || !unit(b.target_rms)
                    || !unit(b.ceiling))
            {
                return Err(Error::Invalid("bed parameters"));
            }
            lane
        }
    };
    if !identifier(lane) {
        return Err(Error::Invalid("lane"));
    }
    Ok(())
}

struct Release {
    start: f32,
    frames: u32,
    cursor: u32,
    curve: Vec<f32>,
}
impl Release {
    fn factor(&mut self) -> Option<f32> {
        if self.cursor >= self.frames {
            return None;
        }
        let t = self.cursor as f32 / self.frames as f32;
        self.cursor += 1;
        if self.curve.is_empty() {
            return Some(self.start * (1. - t));
        }
        let p = t * (self.curve.len() - 1) as f32;
        let i = (p as usize).min(self.curve.len() - 2);
        Some(self.start * (self.curve[i] + p.fract() * (self.curve[i + 1] - self.curve[i])))
    }
}
/// A prepared preview can cover the first download. Only an opted-in
/// soundscape can ask for a one-time cache recheck at that preview's end.
/// Reuse its validated choices, in order, without another network request.
fn after_preview(pack: &Package, action: &Action, selected: &str) -> Option<Box<Action>> {
    let Action::Play {
        mode: Mode::Track,
        bus: Bus::Music,
        offset_frames: 0,
        choices,
        ..
    } = action
    else {
        return None;
    };
    if !pack
        .release()
        .optional
        .iter()
        .any(|c| c == "preview-handoff-1")
    {
        return None;
    }
    let asset = pack.asset(selected).ok()?;
    if asset.format != Format::Prepared || !matches!(asset.source, Source::Library { .. }) {
        return None;
    }
    let higher = choices
        .iter()
        .take_while(|c| c.asset != selected)
        .filter(|c| {
            pack.asset(&c.asset)
                .is_ok_and(|a| matches!(a.source, Source::Object { .. }))
        })
        .cloned()
        .collect::<Vec<_>>();
    if higher.is_empty() {
        return None;
    }
    let mut next = Box::new(action.clone());
    if let Action::Play { choices, .. } = next.as_mut() {
        *choices = higher;
    }
    Some(next)
}

pub(crate) struct Finished {
    pub lane: String,
    pub follow: Option<Box<Action>>,
}

struct Voice {
    lane: String,
    follow: Option<Box<Action>>,
    sound: Sound,
    low_pass: Option<Box<LowPass>>,
    mode: Mode,
    bus: Bus,
    age: u64,
    fade: u32,
    release: Option<Release>,
    balance: [f32; 2],
    motion: Vec<[f32; 2]>,
}
impl Voice {
    fn muted(&self, effects: f32) -> bool {
        self.bus == Bus::Effects && self.mode != Mode::Track && effects == 0.
    }

    fn skip_muted(&mut self, frames: u64) -> bool {
        // One-shots that occurred during silence must not play on unmute.
        if self.mode == Mode::Shot {
            return false;
        }
        if let Some(release) = &mut self.release {
            if frames >= u64::from(release.frames - release.cursor) {
                return false;
            }
            release.cursor += frames as u32;
        }
        self.age += frames;
        self.sound.pcm.skip_muted(frames);
        true
    }
    fn stop(&mut self, frames: u32, curve: Vec<f32>) {
        let start = match &mut self.release {
            Some(r) if frames >= r.frames - r.cursor && frames != 0 => return,
            Some(r) => r.factor().unwrap_or(0.),
            None => 1.,
        };
        self.release = Some(Release {
            start,
            frames,
            cursor: 0,
            curve,
        });
    }
    fn render(&mut self, out: &mut [f32], rate: u32, effects: f32) -> usize {
        let scale = self.sound.gain
            * if self.bus == Bus::Effects {
                effects
            } else {
                1.
            };
        let step = rate / 20;
        let length = out.len() / 2;
        let mut samples = self.sound.pcm.frames(self.age, length);
        for (n, frame) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let mut gain = scale;
            if let Some(release) = &mut self.release {
                let Some(f) = release.factor() else { return n };
                gain *= f;
            }
            if self.age < u64::from(self.fade) {
                gain *= self.age as f32 / self.fade as f32;
            }
            let Some(mut v) = samples.next() else {
                return n;
            };
            if let Some(filter) = &mut self.low_pass {
                v = filter.process(v);
            }
            let mut lr = self.balance;
            if !self.motion.is_empty() {
                let i = (self.age / u64::from(step)).min(self.motion.len() as u64 - 1) as usize;
                let j = (i + 1).min(self.motion.len() - 1);
                let t = (self.age % u64::from(step)) as f32 / step as f32;
                lr = std::array::from_fn(|k| {
                    self.motion[i][k] + t * (self.motion[j][k] - self.motion[i][k])
                });
            }
            self.age += 1;
            frame[0] += v[0] * lr[0] * gain;
            frame[1] += v[1] * lr[1] * gain;
        }
        length
    }
}
enum Command {
    Play(Voice),
    Stop(String, u32, Vec<f32>),
}
impl Command {
    fn lane(&self) -> &str {
        match self {
            Self::Play(v) => &v.lane,
            Self::Stop(l, ..) => l,
        }
    }
    fn bytes(&self) -> usize {
        match self {
            Self::Play(v) => v.sound.pcm.heap_bytes(),
            _ => 0,
        }
    }
}

pub(crate) struct Mixer {
    pub rate: u32,
    pub frame: u64,
    pub effects: f32,
    voices: Vec<Voice>,
    queue: VecDeque<(u64, Command)>,
    pub ended: Vec<Finished>,
    pub started: Vec<String>,
    pub track: Option<Text>,
    pub clipped: u64,
}
impl Mixer {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            frame: 0,
            effects: 1.,
            voices: vec![],
            queue: VecDeque::new(),
            ended: vec![],
            started: vec![],
            track: None,
            clipped: 0,
        }
    }
    pub fn audible(&self) -> bool {
        self.voices.iter().any(|v| !v.muted(self.effects)) || self.next() == Some(self.frame)
    }
    pub fn set_effects(&mut self, level: f32) {
        if self.effects == 0. && level > 0. {
            self.voices.retain_mut(|v| {
                if v.bus != Bus::Effects || v.mode != Mode::Loop || v.age == 0 {
                    return true;
                }
                v.low_pass = v
                    .sound
                    .low_pass_hz
                    .map(|hz| Box::new(LowPass::new(hz, self.rate)));
                v.sound.pcm.rejoin(v.age, self.rate).is_ok()
            });
        }
        self.effects = level;
    }
    pub fn advance(&mut self, frames: u64) {
        if self.effects == 0. && frames != 0 {
            self.voices
                .retain_mut(|v| !v.muted(self.effects) || v.skip_muted(frames));
        }
        self.frame += frames;
    }
    pub fn next(&self) -> Option<u64> {
        self.queue.front().map(|(t, _)| *t)
    }
    /// Ambient sounds may play during a musical rest. The transport and
    /// lock screen should not change track whenever an effect starts.
    pub fn music_active(&self) -> bool {
        self.voices.iter().any(|v| v.bus == Bus::Music)
    }
    pub fn active(&self) -> usize {
        self.voices.len()
    }
    pub fn prepare(
        &mut self,
        p: &Plan,
        pack: &Package,
        initial: bool,
        cancel: &Cancel,
    ) -> Result<()> {
        let count = p.batches.iter().map(|b| b.actions.len()).sum::<usize>();
        if count > 96 || p.batches.len() > MAX_BATCHES || count + self.queue.len() > 128 {
            return Err(Error::Budget);
        }
        for batch in &p.batches {
            if batch.at_frame < self.frame
                || batch.at_frame - self.frame > u64::from(self.rate) * 60
                || batch.actions.is_empty()
            {
                return Err(Error::Invalid("batch time"));
            }
            for a in &batch.actions {
                validate(a, batch.at_frame, self.frame, self.rate, pack)?;
            }
        }
        let mut staged = Vec::new();
        let mut cancel_lanes = Vec::new();
        let mut bytes = self
            .voices
            .iter()
            .map(|v| v.sound.pcm.heap_bytes())
            .sum::<usize>()
            + self.queue.iter().map(|(_, c)| c.bytes()).sum::<usize>();
        let mut voices = self.voices.len()
            + self
                .queue
                .iter()
                .filter(|(_, c)| matches!(c, Command::Play(_)))
                .count();
        for batch in &p.batches {
            let mut waves = WavePool::new();
            for action in &batch.actions {
                let cmd = match action {
                    Action::Cancel { lane } => {
                        cancel_lanes.push(lane.as_str());
                        continue;
                    }
                    Action::Stop {
                        lane,
                        fade_frames,
                        curve,
                    } => Command::Stop(lane.clone(), *fade_frames, curve.clone()),
                    Action::Play {
                        lane,
                        choices,
                        mode,
                        bus,
                        offset_frames,
                        fade_frames,
                        speed,
                        balance,
                        motion,
                        bed,
                    } => {
                        voices += 1;
                        if voices > MAX_VOICES {
                            return Err(Error::Budget);
                        }
                        let sound = Request {
                            choices,
                            effects: *bus == Bus::Effects,
                            mode: *mode,
                            speed: *speed,
                            rate: self.rate,
                            offset: *offset_frames,
                            bed: bed.as_ref(),
                        }
                        .prepare(pack, initial, cancel, &mut waves)?;
                        Command::Play(Voice {
                            lane: lane.clone(),
                            follow: after_preview(pack, action, &sound.asset),
                            low_pass: sound
                                .low_pass_hz
                                .map(|hz| Box::new(LowPass::new(hz, self.rate))),
                            sound,
                            mode: *mode,
                            bus: *bus,
                            age: 0,
                            fade: *fade_frames,
                            balance: *balance,
                            motion: motion.clone(),
                            release: None,
                        })
                    }
                };
                bytes += cmd.bytes();
                if bytes > MAX_MEMORY {
                    return Err(Error::Budget);
                }
                staged.push((batch.at_frame, cmd));
            }
        }
        cancel.check()?;
        // All data is ready. No partial stop or cancellation on validation failure.
        self.queue
            .retain(|(_, c)| !cancel_lanes.contains(&c.lane()));
        for (at, cmd) in staged {
            let i = self.queue.partition_point(|(t, _)| *t <= at);
            self.queue.insert(i, (at, cmd));
        }
        self.apply();
        Ok(())
    }

    fn apply(&mut self) {
        while self.queue.front().is_some_and(|(at, _)| *at <= self.frame) {
            match self.queue.pop_front().unwrap().1 {
                Command::Play(new) => {
                    if new.mode != Mode::Shot {
                        // A same-frame replacement owns the lane, even when
                        // the previous track ended on the final buffered frame.
                        self.ended.retain(|v| v.lane != new.lane);
                        self.voices.retain_mut(|old| {
                            if old.lane == new.lane {
                                if old.age == 0 && old.mode == Mode::Track {
                                    return false;
                                }
                                old.stop(new.fade, vec![]);
                            }
                            true
                        });
                    }
                    if new.mode == Mode::Track {
                        self.track = Some(new.sound.title.clone());
                    }
                    self.started.push(new.sound.asset.clone());
                    self.voices.push(new);
                }
                Command::Stop(lane, frames, curve) => {
                    self.ended.retain(|v| v.lane != lane);
                    for old in &mut self.voices {
                        if old.lane == lane {
                            old.stop(frames, curve.clone());
                        }
                    }
                }
            }
        }
        self.voices
            .retain(|v| !v.release.as_ref().is_some_and(|r| r.frames == 0));
    }
    /// Return only frames backed by active voices. Once all tails finish,
    /// the host sleeps until the next wake or command.
    pub fn render(&mut self, frames: usize, out: &mut Vec<f32>) -> usize {
        out.clear();
        self.apply();
        while out.len() / 2 < frames && self.audible() {
            let mut n = frames - out.len() / 2;
            if let Some(t) = self.next() {
                n = n.min((t - self.frame) as usize);
            }
            let base = out.len();
            out.resize(base + 2 * n, 0.);
            let mut used = 0;
            self.voices.retain_mut(|voice| {
                if voice.muted(self.effects) {
                    return true;
                }
                let count = voice.render(&mut out[base..], self.rate, self.effects);
                used = used.max(count);
                if count < n && voice.mode == Mode::Track && voice.release.is_none() {
                    self.ended.push(Finished {
                        lane: std::mem::take(&mut voice.lane),
                        follow: voice.follow.take(),
                    });
                    self.track = None;
                }
                count == n
            });
            out.truncate(base + used * 2);
            self.advance(used as u64);
            self.apply();
            if used < n {
                break;
            }
        }
        for v in out.iter_mut() {
            if !v.is_finite() {
                *v = 0.;
                self.clipped += 1;
            } else if v.abs() > 1. {
                *v = v.clamp(-1., 1.);
                self.clipped += 1;
            }
        }
        out.len() / 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Pcm;
    fn voice(name: &str, gain: f32) -> Voice {
        Voice {
            lane: name.into(),
            follow: None,
            sound: Sound {
                pcm: Pcm::Buffer {
                    samples: vec![[1.; 2]],
                    cursor: 0,
                    repeat: true,
                },
                gain,
                low_pass_hz: None,
                asset: name.into(),
                title: Text::default(),
            },
            low_pass: None,
            mode: Mode::Loop,
            bus: Bus::Music,
            age: 0,
            fade: 0,
            release: None,
            balance: [1.; 2],
            motion: vec![],
        }
    }
    #[test]
    fn low_pass_keeps_its_history_across_blocks_but_not_replacements() {
        for rate in [24_000, 48_000] {
            let make = || {
                let mut v = voice("stem", 0.25);
                v.low_pass = Some(Box::new(LowPass::new(3000, rate)));
                v
            };
            let mut whole = [0.; 128];
            make().render(&mut whole, rate, 1.);
            let mut split = [0.; 128];
            let mut v = make();
            v.render(&mut split[..10], rate, 1.);
            v.render(&mut split[10..], rate, 1.);
            assert_eq!(whole, split);
            assert!(whole[0] < 0.1 && (whole[126] - 0.25).abs() < 1e-5);
            let mut mixer = Mixer::new(rate);
            mixer.voices.push(make());
            mixer
                .queue
                .push_back((5, Command::Play(voice("stem", 0.25))));
            let mut out = vec![];
            mixer.render(64, &mut out);
            assert_eq!(out[..10], whole[..10]);
            assert!(out[10..].iter().all(|&v| v == 0.25));
        }
    }
    #[test]
    fn short_effects_and_continuous_beds_preserve_a_musical_rest() {
        let mut m = Mixer::new(48_000);
        let mut rain = voice("bed", 0.2);
        rain.bus = Bus::Effects;
        let mut effect = voice("water", 0.1);
        effect.mode = Mode::Shot;
        effect.bus = Bus::Effects;
        m.voices.extend([rain, effect]);
        assert!(m.audible());
        assert!(!m.music_active());
        m.voices.push(voice("melody", 0.3));
        assert!(m.music_active());
        m.queue
            .push_back((0, Command::Stop("melody".into(), 0, Vec::new())));
        assert_eq!(m.render(480, &mut vec![]), 480);
        assert!(m.audible());
        assert!(!m.music_active());
    }
    #[test]
    fn synchronized_change_800_frames_inside_the_fourth_block() {
        let mut m = Mixer::new(24000);
        m.voices.push(voice("a", 0.1));
        for key in ["a", "b"] {
            m.queue.push_back((8000, Command::Play(voice(key, 0.25))));
        }
        let mut block = vec![];
        for _ in 0..3 {
            assert_eq!(m.render(2400, &mut block), 2400);
        }
        m.render(2400, &mut block);
        assert!(block[..1600].iter().all(|v| *v == 0.1));
        assert!(block[1600..].iter().all(|v| *v == 0.5));
        assert_eq!(m.frame, 9600);
    }
    #[test]
    fn muted_loops_leave_the_device_idle_and_rejoin_the_running_clock() {
        let mut m = Mixer::new(48_000);
        let mut ambience = voice("ambience", 1.);
        ambience.bus = Bus::Effects;
        ambience.sound.pcm = Pcm::Buffer {
            samples: vec![[0.1; 2], [0.2; 2], [0.3; 2]],
            cursor: 0,
            repeat: true,
        };
        let mut tail = voice("tail", 0.2);
        tail.bus = Bus::Effects;
        tail.stop(480, vec![]);
        m.voices.extend([ambience, tail]);
        m.effects = 0.;
        let mut block = vec![];
        assert!(!m.audible());
        assert_eq!(m.render(4800, &mut block), 0);
        assert!(block.is_empty());
        assert_eq!(m.frame, 0);
        m.advance(30 * 48_000 + 1);
        assert_eq!(m.active(), 1);
        m.set_effects(1.);
        assert_eq!(m.render(2, &mut block), 2);
        assert_eq!(block, [0.2, 0.2, 0.3, 0.3]);
    }

    #[test]
    fn a_muted_loop_never_extends_the_last_partial_music_block() {
        let mut m = Mixer::new(48_000);
        let mut water = voice("water", 0.5);
        water.bus = Bus::Effects;
        let mut song = voice("song", 0.4);
        song.stop(17, vec![]);
        m.voices.extend([water, song]);
        m.effects = 0.;
        assert_eq!(m.render(1024, &mut vec![]), 17);
        assert_eq!(m.voices[0].age, 17);
        assert!(!m.audible());
    }

    #[test]
    fn shorter_stop_takes_over_a_tail_from_its_current_level() {
        let mut m = Mixer::new(48000);
        let mut v = voice("outro", 0.8);
        v.stop(156000, vec![1., 0.75, 0.]);
        m.voices.push(v);
        let mut block = vec![];
        m.render(24000, &mut block);
        let last = *block.last().unwrap();
        m.voices[0].stop(6000, vec![]);
        m.voices[0].stop(15000, vec![]);
        assert_eq!(m.render(9600, &mut block), 6000);
        assert!((last - block[0]).abs() < 0.0001);
        assert!(block.windows(2).all(|p| p[1] <= p[0]));
        assert!(!m.audible());
    }
    #[test]
    fn successive_track_skips_before_resume_only_fade_the_heard_track() {
        let mut m = Mixer::new(48000);
        let track = |gain| {
            let mut v = voice("music", gain);
            v.mode = Mode::Track;
            v.fade = 4800;
            v
        };
        m.voices.push(track(0.2));
        let mut out = vec![];
        m.render(5000, &mut out);
        for gain in [0.8, 0.4] {
            m.queue.push_back((m.frame, Command::Play(track(gain))));
            m.apply();
        }
        assert_eq!(m.active(), 2);
        m.render(4801, &mut out);
        assert!((out[4800] - 0.3).abs() < 0.0001);
        assert!(m.ended.is_empty());
        assert_eq!(m.active(), 1);
    }
    #[test]
    fn tail_reaches_silence_without_creating_keepalive_blocks() {
        let mut m = Mixer::new(24000);
        m.voices.push(voice("bed", 0.8));
        m.queue
            .push_back((50, Command::Stop("bed".into(), 100, vec![1., 0.75, 0.])));
        let mut block = vec![];
        assert_eq!(m.render(2400, &mut block), 150);
        assert_eq!(block[200], 0.6);
        assert!(block.windows(2).all(|p| p[1] <= p[0]));
        assert_eq!(m.render(2400, &mut block), 0);
        assert!(!m.audible());
    }
}
