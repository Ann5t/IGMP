//! Render three excerpts from an original generated set, without requiring an output device.
use igmp_core::remix::{Player, RATE, sim::simulate};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};
fn main() -> std::io::Result<()> {
    std::fs::create_dir_all("out")?;
    let seed = (0..5000)
        .find(|seed| simulate(*seed, None).route == 6)
        .unwrap();
    let plan = simulate(seed, None);
    let mut player = Player::open(Path::new("out/absent-preview-bank"), seed)?;
    let starts =
        [22, 35, 55].map(|round| plan.events.iter().find(|e| e.round == round).unwrap().ds + 60);
    let mut out = BufWriter::new(File::create("out/S10-preview.wav")?);
    let bytes = RATE * 12 * 3 * 2;
    out.write_all(b"RIFF")?;
    out.write_all(&(bytes + 36).to_le_bytes())?;
    out.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")?;
    out.write_all(&RATE.to_le_bytes())?;
    out.write_all(&(RATE * 2).to_le_bytes())?;
    out.write_all(b"\x02\0\x10\0data")?;
    out.write_all(&bytes.to_le_bytes())?;
    for t in 0..starts[2] + 120 {
        let data = player.block()?;
        for &start in &starts {
            if t == start {
                println!("{}", player.label());
            }
            if t >= start && t < start + 120 {
                for (i, v) in data.into_iter().enumerate() {
                    let j = (t - start) * RATE / 10 + i as u32;
                    let gain = ((12 * RATE - 1 - j).min(j) as f32 / 12000.).min(1.);
                    out.write_all(&((v * gain * 32767.) as i16).to_le_bytes())?;
                }
            }
        }
    }
    out.flush()
}
