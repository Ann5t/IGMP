//! Second-order Butterworth low-pass. Coefficients are computed once per
//! voice, after resampling. No shared history across lanes, channels or tracks.
use std::f32::consts::{PI, SQRT_2};

pub(super) struct LowPass {
    b0: f32,
    a1: f32,
    a2: f32,
    z1: [f32; 2],
    z2: [f32; 2],
}

impl LowPass {
    pub(super) fn new(hz: u16, rate: u32) -> Self {
        let k = (PI * f32::from(hz) / rate as f32).tan();
        let scale = (1. + SQRT_2 * k + k * k).recip();
        Self {
            b0: k * k * scale,
            a1: 2. * (k * k - 1.) * scale,
            a2: (1. - SQRT_2 * k + k * k) * scale,
            z1: [0.; 2],
            z2: [0.; 2],
        }
    }

    #[inline]
    pub(super) fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| {
            let x = input[i] * self.b0;
            let y = x + self.z1[i];
            self.z1[i] = 2. * x - self.a1 * y + self.z2[i];
            self.z2[i] = x - self.a2 * y;
            y
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutoff_is_in_hertz_and_the_other_channel_stays_silent() {
        for rate in [24_000, 48_000] {
            for hz in [80, 3000, 10_000] {
                let mut filter = LowPass::new(hz, rate);
                let mut energy = 0.;
                for i in 0..rate {
                    let phase = (i * u32::from(hz)) % rate;
                    let x = (2. * PI * phase as f32 / rate as f32).sin();
                    let [left, right] = filter.process([x, 0.]);
                    assert_eq!(right, 0.);
                    if i >= rate / 2 {
                        energy += left * left;
                    }
                }
                // Unit sine, half the power at the corner frequency.
                assert!((energy * 8. / rate as f32 - 1.).abs() < 0.002);
            }
        }
    }
}
