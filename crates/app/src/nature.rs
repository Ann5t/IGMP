use super::*;
use igmp_core::ambient::rain;
use igmp_core::ambient::{self, Frame};
use rodio::{MixerDeviceSink, Player, Source, buffer::SamplesBuffer};
use std::sync::atomic::AtomicU32;

struct RainVoice {
    kind: u8,
    player: Player,
    release: Arc<AtomicU32>,
}

// One mono loop with a sample-accurate envelope. No allocations, timers,
// locks or file operations on the mixer thread. Commands sampled every 2 ms.
struct RainSource {
    data: Vec<f32>,
    cursor: usize,
    attack: u32,
    release: Arc<AtomicU32>,
    remaining: u32,
    length: u32,
    level: f32,
}
impl RainSource {
    fn new(data: Vec<f32>, release: Arc<AtomicU32>) -> Self {
        Self {
            data,
            cursor: 0,
            attack: 0,
            release,
            remaining: 0,
            length: 0,
            level: 0.,
        }
    }
}
impl Iterator for RainSource {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.length == 0 && self.cursor.is_multiple_of(48) {
            self.length = self.release.load(Ordering::Relaxed) * (ambient::RATE / 1000);
            self.remaining = self.length;
        }
        let gain = if self.length == 0 {
            if self.level < 1. {
                self.attack += 1;
                self.level = (self.attack as f32
                    / (rain::ATTACK_MS * (ambient::RATE / 1000)) as f32)
                    .min(1.);
            }
            self.level
        } else {
            if self.remaining == 0 {
                return None;
            }
            self.remaining -= 1;
            self.level * rain::gain(1. - self.remaining as f32 / self.length as f32)
        };
        let sample = self.data[self.cursor] * gain;
        self.cursor += 1;
        if self.cursor == self.data.len() {
            self.cursor = 0;
        }
        Some(sample)
    }
}
impl Source for RainSource {
    fn channels(&self) -> rodio::ChannelCount {
        1.try_into().unwrap()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        ambient::RATE.try_into().unwrap()
    }
    fn current_span_len(&self) -> Option<usize> {
        if self.length > 0 {
            Some(self.remaining as usize)
        } else {
            None
        }
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
#[derive(Default)]
pub struct Nature {
    sink: Option<Arc<MixerDeviceSink>>,
    rain: Option<RainVoice>,
    tail: Option<(u64, Player)>,
    shots: Vec<(u64, Player)>,
}
impl Nature {
    pub fn share(&mut self, sink: &Arc<MixerDeviceSink>) {
        if self.sink.is_none() {
            self.sink = Some(sink.clone());
        }
    }
    pub fn device(&mut self) -> Result<Arc<MixerDeviceSink>> {
        if self.sink.is_none() {
            self.sink = Some(Arc::new(
                rodio::DeviceSinkBuilder::from_default_device()?.open_sink_or_fallback()?,
            ));
        }
        Ok(self.sink.as_ref().unwrap().clone())
    }
    pub fn expire(&mut self, now: u64) -> Option<u64> {
        self.shots.retain(|(end, _)| *end > now);
        if self
            .tail
            .as_ref()
            .is_some_and(|(end, p)| *end <= now || p.empty())
        {
            self.tail = None;
        }
        if self.shots.is_empty() && self.rain.is_none() && self.tail.is_none() {
            self.sink = None;
        }
        self.shots
            .iter()
            .chain(self.tail.iter())
            .map(|(end, _)| *end)
            .min()
    }
    pub fn apply(&mut self, f: Frame, lib: &mut Library, r: Rules, j: &mut Journal) -> Result<()> {
        if self.rain.as_ref().is_some_and(|v| v.kind != f.rain)
            && let Some(old) = self.rain.take()
        {
            let ms = rain::duration_ms(old.kind, f.rain != 0);
            old.release.store(ms, Ordering::Relaxed);
            self.tail = Some((j.ms() + u64::from(ms) + 200, old.player));
            j.write("rain_stop", 0)?;
            j.write("rain_release_ms", ms.into())?;
        }
        for k in ambient::RAIN..=ambient::LAST {
            let bed = k <= ambient::ABOVE;
            if bed {
                if f.rain != k || self.rain.is_some() {
                    continue;
                }
            } else if f.shots & (1 << (k - ambient::WATER)) == 0 || self.shots.len() >= 3 {
                continue;
            }
            let data = ambient::render(lib, r, k, j);
            let player = Player::connect_new(self.device()?.mixer());
            if bed {
                let release = Arc::new(AtomicU32::new(0));
                player.append(RainSource::new(data, release.clone()));
                self.rain = Some(RainVoice {
                    kind: k,
                    player,
                    release,
                });
            } else {
                let duration = data.len() as u64 * 1000 / ambient::RATE as u64;
                let data = f.logged_stereo(data, k, j);
                player.append(SamplesBuffer::new(
                    ambient::channels(k).try_into()?,
                    ambient::RATE.try_into()?,
                    data,
                ));
                self.shots.push((j.ms() + duration + 150, player));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_in_attack_and_steady_state() {
        for at in [3500, 30000] {
            for ms in [850, 2200, 4400] {
                let release = Arc::new(AtomicU32::new(0));
                let mut source = RainSource::new(vec![1.; 721], release.clone());
                let last = source.nth(at).unwrap();
                release.store(ms, Ordering::Relaxed);
                let samples: Vec<_> = source.take(24 * ms as usize + 100).collect();
                assert!((24 * ms as usize..24 * ms as usize + 48).contains(&samples.len()));
                assert!((samples[0] - last).abs() < 0.001);
                assert_eq!(samples.last(), Some(&0.));
                assert!(samples.windows(2).all(|x| (x[1] - x[0]).abs() < 0.001));
            }
        }
    }

    #[test]
    #[ignore = "requires IGMP_TEST_OBJECTS with the latest verified rain assets"]
    fn real_rain_release() {
        use std::time::Instant;
        let objects = std::path::PathBuf::from(
            std::env::var_os("IGMP_TEST_OBJECTS").expect("IGMP_TEST_OBJECTS"),
        );
        let dir = std::env::temp_dir().join(format!("igmp-rain-test-{}", std::process::id()));
        let mut log = Journal::open(&dir).unwrap();
        let mut library = Library::new(dir.join("music"), Some(objects.clone()));
        for line in include_str!("../../core/src/pools.tsv").lines() {
            let mut f = line.split_whitespace();
            if f.next() == Some("0") && f.next() == Some("12") {
                let id = f.next().unwrap();
                assert!(objects.join(&id[..2]).join(id).is_file());
            }
        }
        for kind in [ambient::RAIN, ambient::ABOVE] {
            let pcm = ambient::render(&mut library, Rules(108), kind, &mut log);
            let release = Arc::new(AtomicU32::new(0));
            let mut source = RainSource::new(pcm.clone(), release.clone());
            let frames = ambient::RATE as usize * 60;
            let old = SamplesBuffer::new(
                1.try_into().unwrap(),
                ambient::RATE.try_into().unwrap(),
                pcm,
            )
            .repeat_infinite()
            .fade_in(Duration::from_millis(850));
            let start = Instant::now();
            std::hint::black_box(old.take(frames).sum::<f32>());
            let before = start.elapsed();
            let start = Instant::now();
            std::hint::black_box(source.by_ref().take(frames).sum::<f32>());
            let after = start.elapsed();
            let ms = rain::duration_ms(kind, false);
            release.store(ms, Ordering::Relaxed);
            let data: Vec<_> = source.take(24 * ms as usize + 100).collect();
            let power = |a: &[f32]| a.iter().map(|x| x * x).sum::<f32>() / a.len() as f32;
            let ratio = 10. * (power(&data[data.len() - 2400..]) / power(&data[..2400])).log10();
            eprintln!(
                "kind={kind}, before={before:?} after={after:?} tail_frames={} last100ms_db={ratio:.2}",
                data.len()
            );
            assert!(ratio < -16.);
            assert_eq!(data.last(), Some(&0.));
            assert!((24 * ms as usize..24 * ms as usize + 48).contains(&data.len()));
        }
        let path = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .find(|f| f.path().extension().is_some_and(|x| x == "jsonl"))
            .unwrap()
            .path();
        drop(log);
        let events = std::fs::read_to_string(path).unwrap();
        assert!(!events.contains("ambient_synth"));
        assert_eq!(events.matches("ambient_local").count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
