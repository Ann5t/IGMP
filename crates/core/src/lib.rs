pub mod ambient;
#[cfg(target_os = "android")]
mod android;
pub use igmp_journal as journal;
mod local;
pub mod music;
pub mod world;

mod session;
pub use session::{Phase, Session};
pub const SECONDS: usize = 6;
pub fn phrase(track: u8, rate: u32) -> Vec<f32> {
    let notes = if track == 1 {
        [220., 329.628, 415.305, 493.883, 659.255]
    } else {
        [293.665, 440., 554.365, 659.255, 880.]
    };
    (0..rate as usize * SECONDS)
        .map(|i| {
            let t = i as f32 / rate as f32;
            let mut y = 0.;
            for (n, f) in notes.iter().enumerate() {
                let x = t - n as f32 * 0.73;
                if x >= 0. {
                    let p = std::f32::consts::TAU * f * x;
                    y += (p.sin() + 0.16 * (p * 2.001).sin())
                        * (1. - (-20. * x).exp())
                        * (-1.15 * x).exp();
                }
            }
            y * 0.062 * (6. - t).clamp(0., 1.)
        })
        .collect()
}

pub mod assets;
pub mod remix;
#[cfg(test)]
mod tests;
