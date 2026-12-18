//! One deadline per listener. Site properties approximate a small neighbourhood,
//! never a full chunk grid. No block scans or recurring silent audio.
use crate::local::{self, BAT, COW, FIRE, IMPACT, LAVA, Neighbourhood, POP, RABBIT, SHEEP};
pub use crate::local::{COUNT, LAST};
use crate::{
    journal::Journal,
    music::{Library, Rules},
};
mod clip;
mod mood;
pub mod rain;
pub(crate) mod travel;
use clip::Clip;
pub(crate) use clip::Decoded;
#[cfg(test)]
use clip::read_clip;
pub const RATE: u32 = 24000;
pub const RAIN: u8 = 12;
pub const ABOVE: u8 = 13;
pub const WATER: u8 = 14;
pub const THUNDER: u8 = 15;
pub const CAVE: u8 = 16;

#[derive(Clone, Copy)]
pub struct Place {
    pub group: u8,
    pub scene: u8,
    pub site: u64,
    pub rain: bool,
    pub storm: bool,
    pub elapsed: u64,
    pub until: u64,
}
#[derive(Default)]
pub struct Planner {
    location: Option<(u64, u8, u8)>,
    due: [Option<u64>; 2],
    local: Neighbourhood,
    mood: mood::Mood,
    travel: travel::Travel,
}
pub struct Frame {
    pub(crate) motion: [Option<local::Motion>; COUNT],
    pub(crate) remaining: f32,
    pub rain: u8,
    pub shots: u16,
    pub gains: [[f32; 2]; COUNT],
    pub wait: u64,
}
// Number of independent trials until first success (inclusive).
pub(crate) fn trials(probability: f64) -> u64 {
    ((-fastrand::f64()).ln_1p() / (-probability).ln_1p()).floor() as u64 + 1
}
impl Planner {
    pub fn poll(&mut self, p: Place) -> Frame {
        let key = Some((p.site, p.scene, p.group));
        if key != self.location {
            self.travel
                .begin(self.location, p, std::mem::take(&mut self.local));
            self.location = key;
            let mut rng = fastrand::Rng::with_seed(p.site);
            let _ = rng.u8(..4);
            let flow = match p.scene {
                1 | 8 | 9 => false,
                3 | 6 | 7 => rng.u8(1..=3) == 3,
                _ => rng.u8(..8) == 3,
            };
            self.local = Neighbourhood::generate(p, flow, p.scene == 3 && rng.u8(..4) != 0);
        }
        let wet = matches!(p.scene, 0 | 2 | 4..=7);
        let roof = fastrand::Rng::with_seed(p.site).u8(..4) == 0;
        let rain = if p.rain && wet {
            if roof { ABOVE } else { RAIN }
        } else {
            0
        };
        let mut frame = Frame {
            motion: [None; COUNT],
            remaining: 0.,
            rain,
            shots: 0,
            gains: [[1.; 2]; COUNT],
            wait: p.until,
        };
        let light = self.travel.poll(p, &mut self.local, &mut frame);
        if p.storm && wet && p.rain {
            if self.due[0].is_some_and(|d| d <= p.elapsed) {
                local::Point::lightning(&mut frame);
                self.due[0] = None;
            }
            // 9x9 chunk approximation. Both client sounds request no delay.
            self.due[0].get_or_insert_with(|| {
                p.elapsed
                    .saturating_add(trials(1. - 0.99999_f64.powi(81)) * 50)
            });
        } else {
            self.due[0] = None;
        }
        let (play, next) = self.mood.advance(p.elapsed, light);
        self.due[1] = next;
        if play {
            let slot = (CAVE - WATER) as usize;
            frame.shots |= 1 << slot;
            frame.gains[slot] = local::Point::cave();
        }
        for deadline in self.due.into_iter().flatten() {
            frame.wait = frame.wait.min(deadline.saturating_sub(p.elapsed).max(1));
        }
        frame
    }
}

fn recording(lib: &mut Library, rules: Rules, kind: u8, log: &mut Journal) -> Option<Vec<f32>> {
    let Some(track) = lib.pick(rules, kind) else {
        let _ = log.write("ambient_missing", kind.into());
        return None;
    };
    let id = track.asset_tag?;
    let clip = match lib.decoded.get(track.file) {
        Ok(c) => c,
        Err(reason) => {
            let _ = log.write(reason, id);
            return None;
        }
    };
    let _ = log.write("ambient_asset", id);
    let volume = match kind {
        THUNDER => 10000.,
        IMPACT => 2.,
        BAT => 0.1,
        COW => 0.4,
        LAVA | POP => 0.2 + fastrand::f32() * 0.2,
        _ => 1.,
    };
    let gain = if kind <= ABOVE {
        track.gain
    } else {
        effect_gain(volume, track.gain)
    };
    Some(resample(clip, gain, kind))
}
// A fixed headroom allowance for the background mix, independent of recording RMS.
fn effect_gain(event: f32, asset: f32) -> f32 {
    (event * asset).clamp(0., 1.) * 0.23
}
#[cfg(test)]
fn decode(track: crate::music::Track, kind: u8) -> Option<Vec<f32>> {
    Some(resample(&read_clip(track.file).ok()?, track.gain, kind))
}
fn resample(clip: &Clip, gain: f32, kind: u8) -> Vec<f32> {
    let samples = &clip.samples;
    let rate = clip.rate;
    let speed = match kind {
        FIRE => 0.6 + fastrand::f32() * 0.7,
        LAVA | POP => 0.9 + fastrand::f32() * 0.15,
        BAT => 0.95 * (1. + (fastrand::f32() - fastrand::f32()) * 0.2),
        IMPACT => 0.5 + fastrand::f32() * 0.2,
        SHEEP..=RABBIT => 1. + (fastrand::f32() - fastrand::f32()) * 0.2,
        ABOVE => 0.5,
        WATER => fastrand::f32() + 0.5,
        THUNDER => 0.8 + fastrand::f32() * 0.2,
        _ => 1.,
    };
    let step = rate as f32 * speed / RATE as f32;
    let n = ((samples.len() - 1) as f32 / step) as usize;
    (0..n.min(RATE as usize * 30))
        .map(|i| {
            let x = i as f32 * step;
            let k = (x as usize).min(samples.len() - 2);
            (samples[k] + x.fract() * (samples[k + 1] - samples[k])) * gain
        })
        .collect()
}
fn rain_loop(kind: u8, clip: Option<Vec<f32>>) -> Vec<f32> {
    mix_rain(kind, &clip.into_iter().collect::<Vec<_>>())
}
fn mix_rain(kind: u8, clips: &[Vec<f32>]) -> Vec<f32> {
    let mut out = vec![0.; RATE as usize * 12];
    let n = out.len();
    if !clips.is_empty() {
        let mut tick = 0;
        let mut counter = 0;
        while tick < 240 {
            if fastrand::u8(..3) < counter {
                let gain = if kind == ABOVE { 0.045 } else { 0.085 };
                let clip = &clips[fastrand::usize(..clips.len())];
                for (i, s) in clip.iter().enumerate() {
                    out[(tick * 1200 + i) % n] += s * gain;
                }
                counter = 0;
            } else {
                counter += 1;
            }
            tick += 1;
        }
    } else {
        // Original, quiet synthetic rainfall with irregular droplet transients.
        let mut low = 0.;
        let mut drop = 0.;
        let alpha = if kind == ABOVE { 0.09 } else { 0.44 };
        for s in &mut out {
            if fastrand::u32(..120) == 0 {
                drop = fastrand::f32() * 0.06;
            }
            drop *= 0.955;
            low += alpha * (fastrand::f32() * 2. - 1. - low);
            *s = low * (0.027 + drop);
        }
        for i in 0..240 {
            let a = i as f32 / 240.;
            out[i] *= a;
            out[n - 1 - i] *= a;
        }
    }
    out
}
fn synthetic(kind: u8) -> Vec<f32> {
    if (FIRE..=BAT).contains(&kind) {
        return local::synthesize(kind);
    }
    let seconds = if kind == WATER { 2 } else { 5 };
    let mut a = 0.;
    let mut b = 0.;
    let mut phase = 0.;
    let mut pitch = 0.;
    let mut decay = 0.;
    (0..seconds * RATE)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let noise = fastrand::f32() * 2. - 1.;
            a += 0.024 * (noise - a);
            b += 0.012 * (a - b);
            let s = match kind {
                WATER => {
                    if fastrand::u32(..1600) == 0 {
                        pitch = 0.11 + 0.36 * fastrand::f32();
                        decay = 0.018;
                    }
                    phase += pitch;
                    pitch *= 1.00013;
                    decay *= 0.995;
                    a * 0.11 + phase.sin() * decay
                }
                local::SAND | local::GRASS => b * 0.045 * (0.6283 * t).sin(),
                IMPACT => a * 0.3 * (-6. * t).exp(),
                THUNDER => b * 0.74 * (-0.54 * t).exp() * (0.7 + 0.3 * (8. * t).cos()),
                _ => {
                    0.011
                        * ((691. * t + 1.7 * (2.5 * t).sin()).sin() + 0.6 * (1042. * t).sin())
                        * (0.6283 * t).sin()
                }
            };
            s * (t * 9.).min(1.) * ((seconds as f32 - t) * 3.).min(1.)
        })
        .collect()
}
pub fn render(lib: &mut Library, rules: Rules, kind: u8, log: &mut Journal) -> Vec<f32> {
    let clip = recording(lib, rules, kind, log);
    let _ = log.write(
        if clip.is_some() {
            "ambient_local"
        } else {
            "ambient_synth"
        },
        kind.into(),
    );
    let original = clip.is_some();
    let mut audio = if kind <= ABOVE {
        if let Some(first) = clip {
            let mut rain = vec![first];
            for _ in 0..2 {
                if let Some(other) = recording(lib, rules, kind, log) {
                    rain.push(other);
                }
            }
            mix_rain(kind, &rain)
        } else {
            rain_loop(kind, None)
        }
    } else if let Some(data) = clip {
        data
    } else {
        synthetic(kind)
    };
    if original {
        balance(&mut audio, kind);
        if kind <= ABOVE {
            audio.truncate(audio.len() - 2400.min(audio.len() / 3));
        }
    }
    audio
}
// Apply a single constant trim to an entire sound. No fast gain pumping.
fn balance(samples: &mut [f32], kind: u8) {
    if samples.is_empty() {
        return;
    }
    let mut power = 0_f64;
    let mut peak = 0_f32;
    for &v in samples.iter() {
        if kind <= ABOVE {
            power += f64::from(v) * f64::from(v);
        }
        peak = peak.max(v.abs());
    }
    let rms = (power / samples.len() as f64).sqrt() as f32;
    let (target, limit) = match kind {
        RAIN => (0.007, 0.045),
        ABOVE => (0.004, 0.035),
        THUNDER | IMPACT | CAVE => (0.007, 0.085),
        FIRE | WATER => (0.004, 0.06),
        _ => (0.009, 0.08),
    };
    let ceiling = (limit / peak.max(1e-6)).min(1.);
    let trim = if kind <= ABOVE {
        (target / rms.max(1e-6)).min(ceiling)
    } else {
        ceiling
    };
    let len = samples.len();
    for (i, sample) in samples.iter_mut().enumerate() {
        let envelope = if kind <= ABOVE {
            1.
        } else {
            (i as f32 / 72.).min((len - 1 - i) as f32 / 360.).min(1.)
        };
        *sample *= trim * envelope;
    }
    if kind <= ABOVE {
        // Crossfade the join rather than replaying a discontinuity every 12s.
        let overlap = 2400.min(len / 3);
        for i in 0..overlap {
            let t = i as f32 / overlap as f32;
            samples[i] = samples[len - overlap + i] * (1. - t) + samples[i] * t;
        }
    }
}
pub fn channels(kind: u8) -> u16 {
    if kind >= WATER { 2 } else { 1 }
}
// Peak 50 ms stereo RMS after spatial attenuation, before device/music mixing.
// Payload is kind * 10000 + attenuation in tenths of a dB, capped at 120 dB.
fn shot_level(kind: u8, pcm: &[f32]) -> i64 {
    let power = pcm
        .chunks(RATE as usize / 10)
        .map(|chunk| chunk.iter().map(|v| v * v).sum::<f32>() / (RATE as f32 / 10.))
        .fold(0f32, f32::max);
    i64::from(kind) * 10000 + (-100. * power.clamp(1e-12, 1.).log10()).round() as i64
}
impl Frame {
    pub fn logged_stereo(&self, data: Vec<f32>, kind: u8, log: &mut Journal) -> Vec<f32> {
        let pcm = self.stereo(data, kind);
        let _ = log.write("shot_level", shot_level(kind, &pcm));
        pcm
    }
    pub fn stereo(&self, data: Vec<f32>, kind: u8) -> Vec<f32> {
        let i = (kind - WATER) as usize;
        if let Some(motion) = self.motion[i] {
            motion.render(&data, self.remaining)
        } else {
            spatialize(data, kind, self.gains[i])
        }
    }
}
pub fn spatialize(samples: Vec<f32>, kind: u8, gains: [f32; 2]) -> Vec<f32> {
    if channels(kind) == 1 {
        return samples;
    }
    samples
        .into_iter()
        .flat_map(|v| [v * gains[0], v * gains[1]])
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn place(scene: u8) -> Place {
        Place {
            group: 0,
            scene,
            site: 1,
            rain: true,
            storm: true,
            elapsed: 0,
            until: 600000,
        }
    }
    #[test]
    fn rain_exclusions() {
        for scene in [1, 3, 8, 9, 10, 11] {
            let mut plan = Planner::default();
            assert_eq!(plan.poll(place(scene)).rain, 0);
            assert_eq!(plan.due[0], None);
        }
        let mut p = place(2);
        let mut plan = Planner::default();
        assert!(matches!(plan.poll(p).rain, RAIN | ABOVE));
        p.rain = false;
        assert_eq!(plan.poll(p).rain, 0);
        assert_eq!(plan.due[0], None);
    }
    #[test]
    fn cave_timing() {
        let mut p = place(3);
        let mut plan = Planner::default();
        for seed in 0..100 {
            p.site = seed;
            plan.poll(p);
            if plan.due[1].is_some() {
                break;
            }
        }
        assert_eq!(plan.due[1], Some(300000));
        p.elapsed = 299999;
        assert_eq!(plan.poll(p).shots & 4, 0);
        p.elapsed += 1;
        assert_eq!(plan.poll(p).shots & 4, 4);
        assert_eq!(plan.poll(p).shots & 4, 0);
        p.scene = 0;
        plan.poll(p);
        assert_eq!(plan.due[1], None);
    }
    #[test]
    fn changes_keep_storm_deadlines_and_discard_old_sources() {
        let mut plan = Planner::default();
        let mut p = place(2);
        plan.poll(p);
        let due = plan.due[0].unwrap();
        p.scene = 6;
        p.site += 1;
        plan.poll(p);
        assert_eq!(plan.due[0], Some(due));
        p.scene = 1;
        p.elapsed = due;
        let frame = plan.poll(p);
        assert_eq!((frame.shots, frame.rain, frame.wait), (0, 0, p.until));
    }
    #[test]
    #[ignore = "release scheduler benchmark, no audio device"]
    fn event_cost() {
        let start = std::time::Instant::now();
        fastrand::seed(704);
        let mut plan = Planner::default();
        let mut p = place(0);
        let mut polls = 0;
        let mut kinds = 0;
        for site in 0..2880 {
            p.site = site;
            p.scene = [0, 2, 3, 6, 7, 8][site as usize % 6];
            let end = p.elapsed + 600000;
            while p.elapsed < end {
                p.until = end - p.elapsed;
                let frame = plan.poll(p);
                assert!((1..=p.until).contains(&frame.wait));
                kinds |= frame.shots;
                p.elapsed += frame.wait;
                polls += 1;
            }
        }
        eprintln!(
            "20 simulated days {polls} polls in {:?}, mask {kinds:x}",
            start.elapsed()
        );
        assert_eq!(kinds, (1 << COUNT) - 1);
    }
    #[test]
    fn crossing_finishes_and_darkness_accumulates() {
        let mut plan = Planner::default();
        let mut p = place(2);
        p.storm = false;
        plan.poll(p);
        p.scene = 3;
        p.site = (2..1000)
            .find(|site| {
                let mut test = Planner::default();
                test.poll(Place { site: *site, ..p });
                test.local.dark
            })
            .unwrap();
        p.elapsed = 5000;
        let f = plan.poll(p);
        assert_eq!(f.remaining, 24.);
        assert!(f.wait <= 500);
        p.elapsed += 4000;
        assert_eq!(plan.poll(p).remaining, 12.);
        p.elapsed += 4000;
        let f = plan.poll(p);
        assert_eq!(f.remaining, 0.);
        assert!(plan.due[1].is_some());
        assert_eq!(plan.poll(p).remaining, 0.);
    }
    #[test]
    fn event_gain_precedes_clamp_and_quiet_clips_keep_their_ratio() {
        assert_eq!(effect_gain(2., 0.25), 0.115);
        assert_eq!(effect_gain(10000., 1.), 0.23);
        let mut a = vec![0.02; 2000];
        let mut b = vec![0.04; 2000];
        balance(&mut a, WATER);
        balance(&mut b, WATER);
        assert_eq!(b[1000], 2. * a[1000]);
        assert_eq!(a[1000], 0.02);
    }
    #[test]
    fn level_reports_quiet_shots_and_silence() {
        let mut pcm = vec![0.; RATE as usize / 5];
        assert_eq!(shot_level(WATER, &pcm), 141200);
        pcm[..RATE as usize / 10].fill(0.01);
        assert_eq!(shot_level(WATER, &pcm), 140400);
    }
    #[test]
    fn water_is_local() {
        let mut count = 0;
        for site in 0..100 {
            let mut plan = Planner::default();
            let mut p = place(6);
            p.site = site;
            plan.poll(p);
            p.elapsed += 1_000_000;
            let f = plan.poll(p);
            if f.shots & 1 != 0 {
                count += 1;
                assert_ne!(f.gains[0], [1., 1.]);
            }
        }
        assert!((1..100).contains(&count));
    }
    #[test]
    fn pending_thunder_is_cancelled_on_clear() {
        let mut p = place(2);
        let mut plan = Planner::default();
        plan.poll(p);
        p.elapsed = plan.due[0].unwrap();
        p.storm = false;
        assert_eq!(plan.poll(p).shots & 2, 0);
        p.storm = true;
        plan.poll(p);
        p.elapsed = plan.due[0].unwrap();
        assert_eq!(plan.poll(p).shots & 2, 2);
        assert_eq!(plan.poll(p).shots & 2, 0);
    }
    #[test]
    fn isolated_music_is_not_a_sound_effect() {
        let dir = std::env::temp_dir().join(format!("igmp-audio-{}", fastrand::u64(..)));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("song.ogg");
        std::fs::write(&path, b"test personal file").unwrap();
        let mut lib = Library::new(dir.clone(), None);
        let r = Rules(108);
        for k in RAIN..=LAST {
            assert!(lib.pick(r, k).is_none());
        }
        let track = lib.pick(r, 0).unwrap();
        assert!(decode(track, RAIN).is_none());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    #[ignore = "requires IGMP_TEST_OGG, a two-second original Vorbis fixture"]
    fn original_fixture() {
        let path = std::path::PathBuf::from(std::env::var_os("IGMP_TEST_OGG").unwrap());
        for kind in RAIN..=LAST {
            let data = decode(
                crate::music::Track {
                    file: path.clone(),
                    asset_tag: None,
                    gain: 1.,
                },
                kind,
            )
            .unwrap();
            assert!((25000..=99000).contains(&data.len()));
            assert!(data.iter().all(|x| x.is_finite()));
            assert!(data.iter().any(|x| x.abs() > 0.001));
            if kind <= ABOVE {
                let mixed = rain_loop(kind, Some(data));
                assert_eq!(mixed.len(), RATE as usize * 12);
                assert!(mixed.iter().any(|x| x.abs() > 0.0001));
            }
        }
    }
    #[test]
    fn loud_transients_are_bounded() {
        for k in RAIN..=LAST {
            let mut pcm = vec![0.03; 8000];
            pcm[500] = 1.;
            balance(&mut pcm, k);
            assert!(pcm.iter().all(|x| x.abs() <= 0.08501));
            if k > ABOVE {
                assert_eq!(pcm[0], 0.);
                assert_eq!(pcm[7999], 0.);
            }
        }
    }
    #[test]
    fn levels() {
        for k in RAIN..=LAST {
            let v = if k <= ABOVE {
                rain_loop(k, None)
            } else {
                synthetic(k)
            };
            assert!(v.iter().all(|s| s.is_finite() && s.abs() < 1.));
            assert!(v.iter().any(|s| s.abs() > 0.001));
        }
    }
}
