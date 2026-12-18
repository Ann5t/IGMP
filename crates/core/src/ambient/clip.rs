//! Bounded decoder for verified short recordings. The mixer never does file I/O.
use std::{collections::VecDeque, fs::File, io::BufReader, path::PathBuf};

const CACHE: usize = 524288;
pub(super) struct Clip {
    path: PathBuf,
    pub(super) samples: Vec<f32>,
    pub(super) rate: usize,
}
#[derive(Default)]
pub(crate) struct Decoded(VecDeque<Clip>);
impl Decoded {
    pub(super) fn get(&mut self, path: PathBuf) -> Result<&Clip, &'static str> {
        if let Some(i) = self.0.iter().position(|c| c.path == path) {
            let hit = self.0.remove(i).expect("existing entry");
            self.0.push_front(hit);
        } else {
            let clip = read_clip(path)?;
            let mut used = self.0.iter().map(|c| c.samples.capacity()).sum::<usize>()
                + clip.samples.capacity();
            while used > CACHE {
                let Some(old) = self.0.pop_back() else { break };
                used -= old.samples.capacity();
            }
            self.0.push_front(clip);
        }
        Ok(&self.0[0])
    }
}

// Low-pass before each 2:1 reduction. Persist history across Vorbis packets.
// Symmetric 15-tap half-band FIR, normalized for unity DC gain.
#[derive(Default)]
struct HalfBand {
    ring: [f32; 16],
    next: usize,
}
impl HalfBand {
    fn push(&mut self, x: f32) -> Option<f32> {
        self.ring[self.next] = x;
        self.next = (self.next + 1) & 15;
        if self.next % 2 == 1 {
            return None;
        }
        let at = |i: usize| self.ring[(self.next + i) & 15];
        Some(
            0.5 * at(8) + 0.3156 * (at(7) + at(9)) - 0.0769 * (at(5) + at(11))
                + 0.013 * (at(3) + at(13))
                - 0.0017 * (at(1) + at(15)),
        )
    }
}
pub(super) fn read_clip(path: PathBuf) -> Result<Clip, &'static str> {
    let reader = BufReader::new(File::open(&path).map_err(|_| "ambient_open_failed")?);
    let mut stream =
        lewton::inside_ogg::OggStreamReader::new(reader).map_err(|_| "ambient_header_failed")?;
    let ch = stream.ident_hdr.audio_channels as usize;
    let input_rate = stream.ident_hdr.audio_sample_rate as usize;
    if !(1..=2).contains(&ch) || !(8000..=192000).contains(&input_rate) {
        return Err("ambient_format_failed");
    }
    let mut rate = input_rate;
    let mut filters = Vec::new();
    if rate > 96000 {
        while rate >= 48000 && rate.is_multiple_of(2) {
            filters.push(HalfBand::default());
            rate /= 2;
        }
    }
    let mut samples = Vec::new();
    let mut frames = 0;
    while let Some(block) = stream
        .read_dec_packet_itl()
        .map_err(|_| "ambient_decode_failed")?
    {
        frames += block.len() / ch;
        if frames > input_rate * 30 || samples.len() + block.len() / ch > 96000 * 30 {
            return Err("ambient_length_failed");
        }
        // The usual mono case needs neither a channel loop nor a filter.
        if ch == 1 && filters.is_empty() {
            samples.extend(block.iter().map(|v| *v as f32 / 32768.));
            continue;
        }
        let mono = block
            .chunks_exact(ch)
            .map(|f| f.iter().map(|v| *v as f32).sum::<f32>() / (32768. * ch as f32));
        if filters.is_empty() {
            samples.extend(mono);
            continue;
        }
        'frame: for mut x in mono {
            for filter in &mut filters {
                let Some(y) = filter.push(x) else {
                    continue 'frame;
                };
                x = y;
            }
            samples.push(x);
        }
    }
    if samples.len() < 2 {
        return Err("ambient_empty");
    }
    samples.shrink_to_fit();
    Ok(Clip {
        path,
        samples,
        rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires IGMP_CATALOG_ROOTS with verified object directories"]
    fn catalog_effects() {
        use sha1::{Digest, Sha1};
        use std::collections::HashSet;
        let roots = std::env::var_os("IGMP_CATALOG_ROOTS").expect("IGMP_CATALOG_ROOTS");
        let mut cache = Decoded::default();
        let mut seen = HashSet::new();
        let mut groups = HashSet::new();
        let mut effects = 0;
        let mut timings = Vec::new();
        let mut largest = 0;
        let mut peak_cache = 0;
        fastrand::seed(1204);
        for line in include_str!("../pools.tsv").lines() {
            let mut fields = line.split_whitespace();
            groups.insert(fields.next().unwrap());
            let kind: u8 = fields.next().unwrap().parse().unwrap();
            let id = fields.next().unwrap();
            if !seen.insert(id) {
                continue;
            }
            let path = std::env::split_paths(&roots)
                .map(|p| p.join(&id[..2]).join(id))
                .find(|p| p.is_file())
                .unwrap_or_else(|| panic!("missing {id}"));
            let mut file = File::open(&path).unwrap();
            let mut h = Sha1::new();
            let n = std::io::copy(&mut file, &mut h).unwrap();
            assert_eq!(n, fields.next().unwrap().parse::<u64>().unwrap(), "{id}");
            assert_eq!(format!("{:x}", h.finalize()), id);
            if kind < 12 {
                continue;
            }
            effects += 1;
            let start = std::time::Instant::now();
            let clip = cache.get(path).unwrap_or_else(|why| panic!("{id} {why}"));
            let mut rendered = super::super::resample(clip, 1., kind);
            assert!(
                rendered.iter().all(|x| x.is_finite())
                    && rendered.iter().any(|x| x.abs() > 0.00001),
                "{id}"
            );
            if kind == super::super::CAVE {
                let expected = clip.samples.len() * super::super::RATE as usize / clip.rate;
                assert!(rendered.len().abs_diff(expected) <= 4, "{id}");
            }
            if kind >= crate::ambient::WATER {
                crate::ambient::balance(&mut rendered, kind);
                let stereo = crate::ambient::spatialize(rendered, kind, [0.6, 0.8]);
                assert_eq!(stereo.len() % 2, 0);
                assert!(stereo.iter().all(|s| s.abs() <= 0.08501));
                timings.push(start.elapsed());
                largest = largest.max(stereo.capacity() * 4);
            }
            peak_cache =
                peak_cache.max(cache.0.iter().map(|x| x.samples.capacity()).sum::<usize>() * 4);
            assert!(
                cache.0.len() == 1
                    || cache.0.iter().map(|x| x.samples.capacity()).sum::<usize>() <= CACHE
            );
        }
        timings.sort_unstable();
        eprintln!(
            "{} shots decode/trim/stereo incl checks p50 {:?} p95 {:?}, largest PCM {} bytes, peak cache {} bytes",
            timings.len(),
            timings[timings.len() / 2],
            timings[timings.len() * 95 / 100],
            largest,
            peak_cache
        );
        eprintln!(
            "{} groups, {} verified assets, {} effects",
            groups.len(),
            seen.len(),
            effects
        );
        assert_eq!(groups.len(), 12);
        assert!(effects > 0);
    }
    #[test]
    fn decimation_preserves_dc_and_rejects_nyquist() {
        for (input, expected) in [(1., 1.), (-1., 0.)] {
            let mut filter = HalfBand::default();
            let out: Vec<_> = (0..192000)
                .filter_map(|i| filter.push(if i % 2 == 0 { 1. } else { input }))
                .collect();
            assert_eq!(out.len(), 96000);
            assert!(out[10..].iter().all(|x| (*x - expected).abs() < 0.00001));
        }
    }
}
