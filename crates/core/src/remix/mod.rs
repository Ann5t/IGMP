//! Local background audio. One clock drives all voices on both platforms.
pub mod rules;
pub mod sim;
use rules::{Parts, name};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};
pub const RATE: u32 = 24000;
pub const BLOCK: usize = 2400;
type Audio = [f32; BLOCK];
struct Stem {
    late: bool,
    key: u8,
    role: usize,
    file: File,
    frames: u64,
}
struct Bank(Vec<Stem>);
impl Bank {
    fn open(path: &Path) -> io::Result<Self> {
        let mut files = vec![];
        if path.try_exists()? {
            if !path.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "expected a stem directory",
                ));
            }
            for late in [false, true] {
                let phase = if late { "late" } else { "early" };
                let mut expected = None;
                for (role, keys) in rules::ROLES.iter().enumerate() {
                    for &key in *keys {
                        let p = path.join(format!("{phase}-{}-{role}.pcm", key as char));
                        if !p.try_exists()? {
                            continue;
                        }
                        let file = File::open(p)?;
                        let size = file.metadata()?.len();
                        if size % 2 != 0
                            || size < 2 * RATE as u64
                            || expected.is_some_and(|n| n != size)
                        {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "unaligned PCM bank",
                            ));
                        }
                        expected = Some(size);
                        files.push(Stem {
                            late,
                            key,
                            role,
                            file,
                            frames: size / 2,
                        });
                    }
                }
            }
        }
        Ok(Self(files))
    }
    fn read(
        &mut self,
        late: bool,
        key: u8,
        role: usize,
        frame: u64,
        out: &mut Audio,
    ) -> io::Result<bool> {
        let Some(s) = self
            .0
            .iter_mut()
            .find(|s| (s.late, s.key, s.role) == (late, key, role))
        else {
            return Ok(false);
        };
        let mut data = [0u8; BLOCK * 2];
        let pos = frame % s.frames;
        s.file.seek(SeekFrom::Start(pos * 2))?;
        let len = ((s.frames - pos) as usize).min(BLOCK) * 2;
        s.file.read_exact(&mut data[..len])?;
        if len < data.len() {
            s.file.rewind()?;
            s.file.read_exact(&mut data[len..])?;
        }
        for (v, b) in out.iter_mut().zip(data.as_chunks::<2>().0) {
            *v = i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.;
        }
        Ok(true)
    }
}
// Original generated notes. No sample or melody from an existing game.
fn tone(out: &mut Audio, key: u8, role: usize, late: bool, frame: u64) {
    if key == 0 {
        return;
    }
    let tempo = if late { 180 } else { 140 };
    let mut noise = frame as u32 | 1;
    let color = (key % 7) as f32 / 7.;
    for (i, v) in out.iter_mut().enumerate() {
        let ticks = (frame + i as u64) * tempo;
        let beat = (ticks / 1440000) as usize;
        let phase = (ticks % 1440000) as f32 / 1440000.;
        let base = [
            130.8128, 174.614, 110., 146.832, 164.814, 110., 174.614, 195.998,
        ][beat / 4 % 8];
        let hz = match role {
            0 => [523.25, 659.25, 587.33, 880., 783.99, 659.25, 440., 392.]
                [(beat + key as usize) % 8],
            _ => base,
        };
        let tau = std::f32::consts::TAU;
        let t = phase * 60. / tempo as f32;
        let a = hz * t * tau;
        let gate = (phase * 40.).min(1.) * ((1. - phase) * 25.).min(1.);
        *v = gate
            * match role {
                0 => (a.sin() + color * 0.3 * (2. * a).sin()) * (1. - phase).powi(3) * 0.46,
                1 => {
                    let third = if matches!(beat / 4 % 8, 2..=5) {
                        1.189207
                    } else {
                        1.259921
                    };
                    let bell = [2., 3., third * 2., 1.5, 4., third * 2., 3., 2.]
                        [(beat + key as usize) % 8];
                    let swell = (phase * 6.).min(1.) * (1. - 0.65 * phase);
                    let pad = (a.sin() + 0.55 * (a * 1.5).sin() + 0.35 * (a * third).sin()) * swell;
                    (pad + 0.55 * (a * bell).sin() * (1. - phase).powi(3)) * 0.30
                }
                _ => {
                    noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
                    let hiss = (noise as i32 as f32 / 2147483648.) * (1. - phase).powi(12);
                    if beat.is_multiple_of(2) {
                        0.72 * ((72. - t * 55.) * t * tau).sin() * (1. - phase).powi(6)
                            + hiss * 0.13
                    } else {
                        hiss * (0.35 + 0.42 * color)
                    }
                }
            };
    }
}
#[derive(Clone, Copy, Default)]
struct Voice {
    key: u8,
    late: bool,
    origin: u64,
}
impl Voice {
    fn render(self, bank: &mut Bank, role: usize, now: u64) -> io::Result<Audio> {
        let mut out = [0.; BLOCK];
        let frame = now.saturating_sub(self.origin);
        if self.key != 0 && !bank.read(self.late, self.key, role, frame, &mut out)? {
            tone(&mut out, self.key, role, self.late, frame);
        }
        Ok(out)
    }
}
#[derive(Default)]
struct Lane {
    old: Voice,
    new: Voice,
    at: u64,
}
pub struct Player {
    plan: sim::Plan,
    seed: u64,
    ds: u32,
    cursor: usize,
    clock: u64,
    origin: u64,
    late: bool,
    bank: Bank,
    lanes: [Lane; 3],
    parts: Parts,
    round: u8,
    visiting: bool,
    label: String,
}
impl Player {
    pub fn open(path: &Path, seed: u64) -> io::Result<Self> {
        Ok(Self {
            plan: sim::simulate(seed, None),
            seed,
            ds: 0,
            cursor: 0,
            clock: 0,
            origin: 0,
            late: false,
            bank: Bank::open(path)?,
            lanes: Default::default(),
            parts: [0; 3],
            round: 0,
            visiting: false,
            label: String::new(),
        })
    }
    pub fn label(&self) -> &str {
        &self.label
    }
    pub fn next_game(&mut self) {
        self.seed = self.seed.wrapping_add(1);
        self.plan = sim::simulate(self.seed, Some(self.plan.route));
        self.ds = 0;
        self.cursor = 0;
        self.origin = self.clock;
    }
    pub fn block(&mut self) -> io::Result<Audio> {
        if self.ds >= self.plan.end {
            self.next_game()
        }
        while let Some(e) = self
            .plan
            .events
            .get(self.cursor)
            .filter(|e| e.ds <= self.ds)
        {
            if e.late != self.late {
                self.late = e.late;
                self.origin = self.clock
            }
            if self.round != e.round
                || self.parts != e.parts
                || e.visit != self.visiting
                || self.cursor == 0
            {
                let [a, b, c] = e.parts.map(name);
                self.label = format!(
                    "S10 {}-{}{} · {a} / {b} / {c}{}",
                    e.round / 10,
                    e.round % 10,
                    if e.visit { " 观战" } else { "" },
                    if self.bank.0.is_empty() {
                        " · 试听"
                    } else {
                        " · 本地混合"
                    }
                );
                self.round = e.round;
                self.visiting = e.visit;
                self.parts = e.parts;
            }
            self.cursor += 1;
        }
        let mut mix = [0.; BLOCK];
        for (role, lane) in self.lanes.iter_mut().enumerate() {
            let key = self.parts[role];
            if (lane.new.key, lane.new.origin) != (key, self.origin) {
                let bpm = if self.late { 180 } else { 140 };
                let rel = self.clock - self.origin;
                let at = self.origin + (rel * bpm).div_ceil(1440000) * 1440000 / bpm;
                if self.clock >= lane.at + 12000 {
                    lane.old = lane.new
                }
                lane.new = Voice {
                    key,
                    late: self.late,
                    origin: self.origin,
                };
                lane.at = at;
            }
            let len = if role == 0 && !self.late {
                12000
            } else {
                24000
            };
            let next = lane.new.render(&mut self.bank, role, self.clock)?;
            if self.clock >= lane.at + len {
                for (v, x) in mix.iter_mut().zip(next) {
                    *v += x * 0.32
                }
            } else {
                let prev = lane.old.render(&mut self.bank, role, self.clock)?;
                for (i, v) in mix.iter_mut().enumerate() {
                    let w = ((self.clock + i as u64).saturating_sub(lane.at) as f32 / len as f32)
                        .min(1.);
                    *v += (prev[i] * (1. - w) + next[i] * w) * 0.32;
                }
            }
        }
        self.ds += 1;
        self.clock += BLOCK as u64;
        Ok(mix)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audio_clock() {
        let mut a = Player::open(Path::new("no-pack-test"), 7).unwrap();
        let mut b = Player::open(Path::new("no-pack-test"), 7).unwrap();
        let mut max = 0f32;
        for _ in 0..1600 {
            let data = a.block().unwrap();
            assert_eq!(data, b.block().unwrap());
            for v in data {
                assert!(v.is_finite() && v.abs() < 1.);
                max = max.max(v.abs());
            }
        }
        assert!(max > 0.05);
        assert!(a.label().contains("S10"));
        let r = a.plan.route;
        a.next_game();
        assert_ne!(r, a.plan.route);
    }
}
#[cfg(target_os = "android")]
mod android;
#[cfg(test)]
mod pack_checks {
    use super::*;
    #[test]
    fn local_pack_wrap_and_reject_skew() {
        let p =
            std::env::temp_dir().join(format!("igmp-{}-{}", std::process::id(), fastrand::u64(..)));
        std::fs::create_dir(&p).unwrap();
        let wave: Vec<u8> = (0..24000i16).flat_map(i16::to_le_bytes).collect();
        std::fs::write(p.join("early-D-1.pcm"), &wave).unwrap();
        let mut bank = Bank::open(&p).unwrap();
        let mut data = [0.; BLOCK];
        assert!(bank.read(false, b'D', 1, 23999, &mut data).unwrap());
        assert_eq!(data[0], 23999. / 32768.);
        assert_eq!(data[1], 0.);
        assert!(!bank.read(true, b'D', 1, 0, &mut data).unwrap());
        drop(bank);
        std::fs::write(p.join("early-D-2.pcm"), [&wave[..], &wave[..]].concat()).unwrap();
        assert!(Bank::open(&p).is_err());
        std::fs::remove_file(p.join("early-D-1.pcm")).unwrap();
        std::fs::remove_file(p.join("early-D-2.pcm")).unwrap();
        std::fs::remove_dir(p).unwrap();
    }
}
