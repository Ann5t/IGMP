//! A finite score for the original previews. Event order is the mix order.
//! Both pack tools and native playback use this renderer. No code from a
//! score is executed, and any block can start without rendering its prefix.
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

pub const RATE: usize = 48_000;
pub const BLOCK: usize = 1024;
pub const MAX_BYTES: usize = 192 * 1024;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Voice {
    Tone {
        step: f32,
        volume: f32,
        bright: f32,
    },
    Kit {
        seed: u32,
        kick: bool,
        hit: bool,
        hat: u8,
    },
    Sweep {
        root: f32,
        slope: f32,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub at: usize,
    pub length: usize,
    pub voice: Voice,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Score {
    pub frames: usize,
    pub gain: f32,
    pub events: Vec<Event>,
}

/// Skip silent steps or seek inside a drum hit with the same noise phase.
/// Repeated squaring of the affine state transition takes O(log frames).
pub fn advance(mut seed: u32, mut frames: usize) -> u32 {
    let (mut mul, mut add) = (1664525u32, 1013904223u32);
    while frames != 0 {
        if frames & 1 != 0 {
            seed = seed.wrapping_mul(mul).wrapping_add(add);
        }
        add = add.wrapping_mul(mul.wrapping_add(1));
        mul = mul.wrapping_mul(mul);
        frames >>= 1;
    }
    seed
}

fn noise(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    (*seed as i32 as f32) / 2147483648.
}

impl Voice {
    fn valid(self) -> bool {
        match self {
            Self::Tone {
                step,
                volume,
                bright,
            } => {
                (0.0..=3.0).contains(&step)
                    && (0.0..=1.0).contains(&volume)
                    && (0.0..=1.0).contains(&bright)
            }
            Self::Kit { hat, .. } => matches!(hat, 0 | 9 | 22),
            Self::Sweep { root, slope } => {
                (1.0..=4000.0).contains(&root) && (-4000.0..=4000.0).contains(&slope)
            }
        }
    }

    fn mix(self, offset: usize, len: usize, out: &mut [f32]) {
        let range = offset..offset + out.len();
        match self {
            Self::Tone {
                step,
                volume,
                bright,
            } => {
                for (sample, i) in out.iter_mut().zip(range) {
                    let x = i as f32 / len as f32;
                    let attack = (i as f32 / ((0.038 - 0.033 * bright) * RATE as f32)).min(1.);
                    let env = attack * (1. - x) * (1. - x * bright);
                    let phase = i as f32 * step;
                    let tone = phase.sin()
                        + bright
                            * (1. - x)
                            * (0.38 * (2. * phase).sin() + 0.2 * (3. * phase).sin());
                    *sample += tone * env * volume;
                }
            }
            Self::Kit {
                seed,
                kick,
                hit,
                hat,
            } => {
                let mut state = advance(seed, offset);
                let mut last = if offset == 0 {
                    0.
                } else {
                    state as i32 as f32 / 2147483648.
                };
                for (sample, i) in out.iter_mut().zip(range) {
                    let x = i as f32 / len as f32;
                    let t = x * 0.25;
                    let v = noise(&mut state);
                    let mut sound = 0.;
                    if kick {
                        sound += 0.81
                            * (TAU * (51. * t + 2.4 * (1. - (-50. * t).exp()))).sin()
                            * (1. - x).powi(4);
                    }
                    if hit {
                        sound += (v * 0.45 + 0.27 * (TAU * 177. * t).sin()) * (1. - x).powi(5);
                    }
                    if hat != 0 {
                        sound += (v - last) * 0.13 * (1. - x).powi(i32::from(hat));
                    }
                    last = v;
                    *sample += sound * (i as f32 / 16.).min(1.);
                }
            }
            Self::Sweep { root, slope } => {
                let mut seed = advance(1, offset);
                for (sample, i) in out.iter_mut().zip(range) {
                    let t = i as f32 / RATE as f32;
                    let x = i as f32 / len as f32;
                    let a = TAU * t * (root + 0.5 * x * slope);
                    let hit = (1. - (x * 4.).fract()).powi(4);
                    let env = (t * 65.).min(1.) * ((1. - x) * 12.).min(1.);
                    *sample += env
                        * (0.24 * (a.sin() + 0.4 * (1.5 * a).sin()) * (1. - x)
                            + 0.16 * (TAU * t * 82.4069).sin() * (0.25 + hit)
                            + noise(&mut seed) * 0.11 * (hit + x * x));
                }
            }
        }
    }
}

impl Score {
    pub fn encode(&self) -> Vec<u8> {
        let bytes = serde_json::to_vec(self).expect("serialize score");
        assert!(Self::decode(&bytes).is_some(), "invalid score");
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let score: Self = serde_json::from_slice(bytes).ok()?;
        if !(BLOCK..=RATE * 120).contains(&score.frames)
            || !(1..=1536).contains(&score.events.len())
            || !(0.0..=8.0).contains(&score.gain)
            || score.gain == 0.
        {
            return None;
        }
        // Limit work per output block, including tails crossing the loop seam.
        let mut counts = vec![0u8; score.frames.div_ceil(BLOCK)];
        for e in &score.events {
            if !e.voice.valid() || e.at >= score.frames || !(1..=score.frames).contains(&e.length) {
                return None;
            }
            let end = e.at + e.length;
            for (a, b) in [
                (e.at, end.min(score.frames)),
                (0, end.saturating_sub(score.frames)),
            ] {
                for count in &mut counts[a / BLOCK..b.div_ceil(BLOCK)] {
                    *count += 1;
                    if *count > 32 {
                        return None;
                    }
                }
            }
        }
        Some(score)
    }

    /// Mix an interval inside one cycle. A tail may wrap once.
    pub fn mix(&self, start: usize, out: &mut [f32]) {
        out.fill(0.);
        let end = start + out.len();
        for e in &self.events {
            let stop = e.at + e.length;
            let a = start.max(e.at);
            let b = end.min(stop);
            if a < b {
                e.voice
                    .mix(a - e.at, e.length, &mut out[a - start..b - start]);
            }
            let wrapped = stop.saturating_sub(self.frames).min(end);
            if start < wrapped {
                e.voice.mix(
                    self.frames - e.at + start,
                    e.length,
                    &mut out[..wrapped - start],
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seek_including_noise_and_wrapped_tails() {
        let score = Score {
            frames: 5137,
            gain: 0.5,
            events: vec![
                Event {
                    at: 4550,
                    length: 1200,
                    voice: Voice::Tone {
                        step: 0.7,
                        volume: 0.4,
                        bright: 0.3,
                    },
                },
                Event {
                    at: 4031,
                    length: 2311,
                    voice: Voice::Kit {
                        seed: 91,
                        kick: true,
                        hit: true,
                        hat: 9,
                    },
                },
                Event {
                    at: 100,
                    length: 4512,
                    voice: Voice::Sweep {
                        root: 100.,
                        slope: -20.,
                    },
                },
            ],
        };
        let score = Score::decode(&score.encode()).unwrap();
        let mut all = vec![0.; score.frames];
        score.mix(0, &mut all);
        assert_ne!(all[0], 0.);
        for start in [0, 1, 192, 512, 3907, 4117, 5120] {
            let mut part = vec![0.; (score.frames - start).min(765)];
            score.mix(start, &mut part);
            assert_eq!(part, &all[start..start + part.len()]);
        }
    }
    #[test]
    fn rejects_excess_work_bad_ranges_and_unsupported_voices() {
        let mut part = Score {
            frames: 2048,
            gain: 1.,
            events: vec![],
        };
        let valid = |s: &Score| Score::decode(&serde_json::to_vec(s).unwrap()).is_some();
        for _ in 0..32 {
            part.events.push(Event {
                at: 1900,
                length: 500,
                voice: Voice::Kit {
                    seed: 3,
                    kick: true,
                    hit: false,
                    hat: 9,
                },
            });
        }
        assert!(valid(&part));
        part.events.push(Event {
            at: 42,
            length: 2,
            voice: Voice::Sweep {
                root: 10.,
                slope: 40.,
            },
        });
        assert!(!valid(&part));
        part.events.truncate(1);
        part.events[0].length = usize::MAX;
        assert!(!valid(&part));
        part.events[0].length = 2;
        part.events[0].at = usize::MAX;
        assert!(!valid(&part));
        assert!(Score::decode(br#"{"voice":"unknown"}"#).is_none());
    }
}
