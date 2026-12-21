//! Render just the part being heard. Short loops memoize a single cycle
//! while active. A long introduction or a one-shot uses one block only.
//! The mixer pulls on its worker, never on the device callback.
use super::{Error, Result, Stream, resample, source_position};
use igmp_protocol::score::{BLOCK, MAX_BYTES, RATE, Score};
use std::{fs::File, io::Read};

const CACHE_FRAMES: usize = 12 * RATE;
pub(super) const BUDGET: usize = 2 * 1024 * 1024;

struct Instrument {
    score: Score,
    cursor: usize,
    repeat: bool,
    pcm: Vec<i16>,
    ready: Vec<bool>,
    current: usize,
}

impl Instrument {
    fn new(score: Score, cursor: usize, repeat: bool) -> Self {
        let cache = repeat && score.frames <= CACHE_FRAMES;
        let capacity = if cache { score.frames } else { BLOCK };
        Self {
            score,
            cursor,
            repeat,
            pcm: vec![0; capacity],
            ready: if cache {
                vec![false; capacity.div_ceil(BLOCK)]
            } else {
                Vec::new()
            },
            current: usize::MAX,
        }
    }

    fn fill(&mut self, block: usize) {
        let start = block * BLOCK;
        let count = BLOCK.min(self.score.frames - start);
        let mut samples = [0.; BLOCK];
        self.score.mix(start, &mut samples[..count]);
        let index = if self.ready.is_empty() { 0 } else { start };
        for (value, sample) in self.pcm[index..index + count].iter_mut().zip(samples) {
            // The same 16-bit quantization as the original handoff WAVs.
            *value = (sample * self.score.gain * 32767.) as i16;
        }
    }
}

impl Iterator for Instrument {
    type Item = [f32; 2];
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.cursor == self.score.frames {
            if !self.repeat {
                return None;
            }
            self.cursor = 0;
        }
        let block = self.cursor / BLOCK;
        if block != self.current {
            if self.ready.is_empty() {
                self.fill(block);
            } else if !self.ready[block] {
                self.fill(block);
                self.ready[block] = true;
            }
            self.current = block;
        }
        let index = if self.ready.is_empty() {
            self.cursor % BLOCK
        } else {
            self.cursor
        };
        let sample = self.pcm[index] as f32 / 32768.;
        self.cursor += 1;
        Some([sample; 2])
    }
}

pub(super) fn from_file(file: File, rate: u32, offset: u64, repeat: bool) -> Result<Stream> {
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    let score = Score::decode(&bytes).ok_or(Error::Invalid("preview score"))?;
    let (start, phase, past) =
        source_position(RATE as u32, rate, score.frames as u64, offset, repeat)?;
    let input = Instrument::new(score, start as usize, repeat);
    Ok(resample::stream(input, RATE as u32, rate, phase, past))
}

#[cfg(test)]
mod tests {
    use super::*;
    use igmp_protocol::score::{Event, Voice};
    fn score(n: usize) -> Score {
        Score {
            frames: n,
            gain: 0.5,
            events: vec![
                Event {
                    at: n - 250,
                    length: 1541,
                    voice: Voice::Tone {
                        step: 0.1,
                        volume: 0.8,
                        bright: 0.4,
                    },
                },
                Event {
                    at: 20,
                    length: 1800,
                    voice: Voice::Kit {
                        seed: 55,
                        kick: true,
                        hit: true,
                        hat: 9,
                    },
                },
            ],
        }
    }
    #[test]
    fn only_a_signed_library_can_supply_a_score() {
        use crate::{
            catalog::{Manifest, Source},
            fixtures::Lab,
        };
        use serde_json::json;
        let lab = Lab::new();
        let mut r = lab.release("music", 1, 0);
        let mut m:Manifest=serde_json::from_value(json!({
            "id":"music","revision":1,"save_version":0,"next":{"en":"Next","zh":"下一个"},
            "program":{"type":"playlist","tracks":["part"],"gap_ms":0,"background":""},
            "assets":{"part":{"format":"score","source":{"type":"library","file":lab.blob(&score(3301).encode())}}}
        })).unwrap();
        assert!(m.validate(&r, &[]).is_err());
        r.required.push("score-1".into());
        m.validate(&r, &[]).unwrap();
        m.assets.get_mut("part").unwrap().source = Source::Import {
            name: "local.wav".into(),
        };
        assert!(m.validate(&r, &[]).is_err());
    }

    #[test]
    fn lazy_first_block_repeat_and_seek_match_whole_render() {
        let s = score(3301);
        let mut expected = vec![0.; s.frames];
        s.mix(0, &mut expected);
        let quantized: Vec<_> = expected
            .into_iter()
            .map(|v| (v * s.gain * 32767.) as i16 as f32 / 32768.)
            .collect();
        let mut source = Instrument::new(s, 3125, true);
        assert_eq!(source.next(), Some([quantized[3125]; 2]));
        assert_eq!(source.ready, [false, false, false, true]);
        for i in 3126..14013 {
            assert_eq!(source.next(), Some([quantized[i % 3301]; 2]));
        }
        assert!(source.ready.iter().all(|v| *v));
        let mut once = Instrument::new(score(3301), 409, false);
        assert_eq!(once.pcm.len(), BLOCK);
        for v in &quantized[409..] {
            assert_eq!(once.next(), Some([*v; 2]));
        }
        assert_eq!(once.next(), None);
        let mut long = Instrument::new(score(96 * RATE), 96 * RATE - 1, true);
        assert_eq!(long.pcm.len(), BLOCK);
        assert!(long.next().is_some());
        assert!(long.next().is_some());
    }
    #[test]
    fn rejects_broken_scores_and_resamples_on_same_clock_as_wave() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("voice");
        std::fs::write(&path, b"{").unwrap();
        assert!(from_file(File::open(&path).unwrap(), 48_000, 0, false).is_err());
        std::fs::write(&path, score(3301).encode()).unwrap();
        let read = |offset, repeat| from_file(File::open(&path).unwrap(), 24_000, offset, repeat);
        assert!(read(1651, false).is_err());
        let a: Vec<_> = read(0, true).unwrap().skip(1023 * 2).take(5060).collect();
        let b: Vec<_> = read(1023, true).unwrap().take(5060).collect();
        assert_eq!(a, b);
    }
}
