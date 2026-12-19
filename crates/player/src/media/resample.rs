//! Source frames in, interleaved stereo out. Tables are prepared off the
//! device callback. A rational clock keeps independent voices at the same fractional
//! position, including when a voice is opened partway through a loop.
use super::Stream;
use std::{
    f64::consts::PI,
    iter,
    sync::{Arc, LazyLock},
};

const TAPS: usize = 128;
pub(super) const HISTORY: usize = TAPS / 2 - 1;
type Frame = [f32; 2];
type Filters = Arc<[[f32; TAPS]]>;

fn filters(from: u32, to: u32) -> Filters {
    let mut a = from;
    let mut b = to;
    while b != 0 {
        (a, b) = (b, a % b);
    }
    // 160 exact phases at 44.1 -> 48 kHz. Bound the table for unusual rates.
    let phases = (to / a).min(512);
    let cutoff = 0.955 * (f64::from(to) / f64::from(from)).min(1.);
    (0..=phases)
        .map(|phase| {
            let fraction = f64::from(phase) / f64::from(phases);
            let mut taps = [0.; TAPS];
            let mut sum = 0.;
            for (i, tap) in taps.iter_mut().enumerate() {
                let x = i as f64 - HISTORY as f64 - fraction;
                let t = PI * x;
                let theta = t / (TAPS / 2) as f64;
                let window = 0.42 + 0.50 * theta.cos() + 0.08 * (2. * theta).cos();
                let v = window
                    * if x == 0. {
                        cutoff
                    } else {
                        (cutoff * t).sin() / t
                    };
                sum += v;
                *tap = v as f32;
            }
            for tap in &mut taps {
                *tap /= sum as f32;
            }
            taps
        })
        .collect()
}

static CD_TO_MIX: LazyLock<Filters> = LazyLock::new(|| filters(44_100, 48_000));
static MIX_TO_CD: LazyLock<Filters> = LazyLock::new(|| filters(48_000, 44_100));

fn table(from: u32, to: u32) -> Filters {
    match (from, to) {
        (44_100, 48_000) => CD_TO_MIX.clone(),
        (48_000, 44_100) => MIX_TO_CD.clone(),
        _ => filters(from, to),
    }
}

/// A symmetric filter with a rational clock. Create and retarget on a worker.
/// Once prepared, `next` needs no allocation, synchronization or trig functions.
pub(crate) struct Converter {
    from: u32,
    to: u32,
    phase: u32,
    table: Filters,
    // A mirrored ring keeps each dot product contiguous across block boundaries.
    ring: [Frame; 2 * TAPS],
    head: usize,
    filled: usize,
}

impl Converter {
    pub(crate) fn new(from: u32, to: u32, phase: u32, past: usize) -> Self {
        Self {
            from,
            to,
            phase,
            table: table(from, to),
            ring: [[0.; 2]; 2 * TAPS],
            head: 0,
            filled: HISTORY - past,
        }
    }

    pub(crate) fn retarget(&mut self, rate: u32) {
        if self.to != rate {
            self.table = table(self.from, rate);
            self.phase = (u64::from(self.phase) * u64::from(rate) / u64::from(self.to)) as u32;
            self.to = rate;
        }
    }

    pub(crate) fn buffered(&self) -> usize {
        self.filled.saturating_sub(HISTORY)
    }

    #[inline]
    fn dot(&self, coeff: &[f32; TAPS]) -> Frame {
        let mut acc = [[0.; 2]; 4];
        let window = &self.ring[self.head..self.head + TAPS];
        for (xs, ks) in window
            .as_chunks::<4>()
            .0
            .iter()
            .zip(coeff.as_chunks::<4>().0)
        {
            for i in 0..4 {
                acc[i][0] += xs[i][0] * ks[i];
                acc[i][1] += xs[i][1] * ks[i];
            }
        }
        [0, 1].map(|i| (acc[0][i] + acc[1][i]) + (acc[2][i] + acc[3][i]))
    }

    #[inline]
    pub(crate) fn next(&mut self, mut pull: impl FnMut() -> Option<Frame>) -> Option<Frame> {
        while self.filled < TAPS {
            let Some(frame) = pull() else { break };
            let i = (self.head + self.filled) % TAPS;
            self.ring[i] = frame;
            self.ring[i + TAPS] = frame;
            self.filled += 1;
        }
        if self.buffered() == 0 {
            return None;
        }
        let y = if self.from == self.to {
            self.ring[self.head + HISTORY]
        } else {
            let p = self.phase as usize * (self.table.len() - 1);
            let i = p / self.to as usize;
            let mut frame = self.dot(&self.table[i]);
            let extra = p % self.to as usize;
            if extra != 0 {
                let next = self.dot(&self.table[i + 1]);
                let f = extra as f32 / self.to as f32;
                frame = [0, 1].map(|c| frame[c] + (next[c] - frame[c]) * f);
            }
            frame
        };
        self.phase += self.from;
        while self.phase >= self.to {
            self.phase -= self.to;
            if self.buffered() == 0 {
                continue;
            }
            self.ring[self.head] = [0.; 2];
            self.ring[self.head + TAPS] = [0.; 2];
            self.head = (self.head + 1) % TAPS;
            self.filled -= 1;
        }
        Some(y)
    }
}

/// `input` starts `past` frames before the requested source frame. An
/// unlooped stream has silence outside its bounds. A loop supplies samples
/// from its tail for the first filter window, even on a cold start.
pub(super) fn stream(
    input: impl Iterator<Item = Frame> + Send + 'static,
    from: u32,
    to: u32,
    phase: u32,
    past: usize,
) -> Stream {
    if from == to {
        return Box::new(input.flatten());
    }
    let mut converter = Converter::new(from, to, phase, past);
    let mut input = input.fuse();
    Box::new(iter::from_fn(move || converter.next(|| input.next())).flatten())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(freq: f64, from: u32, to: u32) -> f32 {
        let signal = (0..from).map(move |i| {
            let s = (2. * PI * freq * f64::from(i) / f64::from(from)).sin() as f32;
            [s, -s]
        });
        let y: Vec<_> = stream(signal, from, to, 0, 0).collect();
        assert_eq!(y.len(), to as usize * 2);
        let middle = &y[256..y.len() - 256];
        assert!(middle.as_chunks::<2>().0.iter().all(|v| v[0] == -v[1]));
        (middle.iter().map(|s| s * s).sum::<f32>() / middle.len() as f32).sqrt()
    }

    #[test]
    fn preserves_upper_band_and_rejects_folding_at_the_output_limit() {
        for hz in [450., 15_500., 18_500., 20_000.] {
            assert!((rms(hz, 44_100, 48_000) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.003);
        }
        assert!(rms(32_000., 96_000, 48_000) < 0.001);
        assert!(rms(18_000., 44_100, 24_000) < 0.001);
    }
}
