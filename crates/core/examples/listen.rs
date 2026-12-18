//! Deterministic offline spatial preview, using no installed recordings.
use igmp_core::{
    ambient::{self, LAST, Place, Planner, RATE, WATER},
    journal::Journal,
    music::{Library, Rules},
};
use std::{
    io::{self, Write},
    path::Path,
};

fn main() -> io::Result<()> {
    let root = Path::new("lab/listen");
    let mut log = Journal::open(root)?;
    let mut lib = Library::new(root.join("empty"), None);
    let mut output = Vec::<f32>::new();
    for (scene, site, target) in [(2, 2, 17), (0, 8, 23), (3, 8, 19)] {
        let mut mix = vec![0.; 12 * RATE as usize * 2];
        // Pick a deterministic interval that demonstrates this source early.
        for seed in 0..10000 {
            fastrand::seed(seed);
            let mut plan = Planner::default();
            let mut p = Place {
                scene,
                site,
                group: 0,
                rain: false,
                storm: false,
                elapsed: 0,
                until: 12000,
            };
            let mut events = Vec::new();
            while p.elapsed < 11000 {
                let f = plan.poll(p);
                for k in WATER..=LAST {
                    let slot = (k - WATER) as usize;
                    if f.shots & (1 << slot) != 0 {
                        events.push((p.elapsed, k, f.gains[slot]));
                    }
                }
                p.elapsed += f.wait;
            }
            if !events.iter().any(|&(t, k, _)| k == target && t < 1600)
                || !events.iter().any(|&(t, k, _)| k == target && t > 6000)
                || (scene == 3 && !events.iter().any(|&(_, k, _)| k == 18))
            {
                continue;
            }
            for (t, k, gains) in events {
                println!("scene {scene} at {t}ms kind {k} {gains:?}");
                let pcm = ambient::render(&mut lib, Rules(108), k, &mut log);
                let pcm = ambient::spatialize(pcm, k, gains);
                let offset = t as usize * RATE as usize / 1000 * 2;
                for (dst, s) in mix[offset..].iter_mut().zip(pcm) {
                    *dst += s;
                }
            }
            break;
        }
        assert!(mix.iter().any(|s| s.abs() > 0.0001));
        let len = mix.len();
        for (i, x) in mix.iter_mut().enumerate() {
            *x *= ((len - i) as f32 / RATE as f32).min(1.);
        }
        output.extend(mix);
    }
    let gain = 0.46 / output.iter().fold(0_f32, |a, v| a.max(v.abs()));
    let bytes = output.len() as u32 * 2;
    let mut wav = io::BufWriter::new(std::fs::File::create("out/igmp-spatial.wav")?);
    wav.write_all(b"RIFF")?;
    wav.write_all(&(36 + bytes).to_le_bytes())?;
    wav.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x02\0")?;
    wav.write_all(&RATE.to_le_bytes())?;
    wav.write_all(&(RATE * 4).to_le_bytes())?;
    wav.write_all(b"\x04\0\x10\0data")?;
    wav.write_all(&bytes.to_le_bytes())?;
    for s in output {
        wav.write_all(&((s * gain * 32767.) as i16).to_le_bytes())?;
    }
    wav.flush()
}
