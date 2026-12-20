//! Seekable PCM for synchronised loops. Restrict this reader to fixed-width
//! integer RIFF/WAVE so an offset is exact and never needs a full-track decode.
use super::{Error, Result, Stream, resample};
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
};

struct Wave {
    file: BufReader<File>,
    data: u64,
    frames: u64,
    remaining: u64,
    channels: usize,
    width: usize,
    repeat: bool,
}

fn word(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}

fn dword(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn header(file: &mut File) -> Result<(u32, usize, usize, u64, u64)> {
    let mut head = [0; 12];
    file.read_exact(&mut head)?;
    let end = u64::from(dword(&head[4..])) + 8;
    if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" || end != file.metadata()?.len() {
        return Err(Error::Invalid("wave container"));
    }
    let mut format = None;
    let mut position = 12;
    // Bound header parsing even for an imported file with empty chunks.
    for _ in 0..128 {
        if position + 8 > end {
            break;
        }
        file.seek(SeekFrom::Start(position))?;
        let mut chunk = [0; 8];
        file.read_exact(&mut chunk)?;
        let len = u64::from(dword(&chunk[4..]));
        position += 8;
        if position + len > end {
            return Err(Error::Invalid("wave chunk"));
        }
        match &chunk[..4] {
            b"fmt " if len >= 16 && format.is_none() => {
                let mut fmt = [0; 40];
                file.read_exact(&mut fmt[..len.min(40) as usize])?;
                let channels = word(&fmt[2..]);
                let hz = dword(&fmt[4..]);
                let bits = word(&fmt[14..]);
                let pcm = word(&fmt) == 1
                    || (word(&fmt) == 0xfffe
                        && len >= 40
                        && word(&fmt[16..]) >= 22
                        && word(&fmt[18..]) == bits
                        && fmt[24..] == [1, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
                if !pcm
                    || !matches!(channels, 1 | 2)
                    || !(8000..=192000).contains(&hz)
                    || !matches!(bits, 16 | 24 | 32)
                    || word(&fmt[12..]) != channels * (bits / 8)
                    || dword(&fmt[8..]) != hz * u32::from(channels * (bits / 8))
                {
                    return Err(Error::Invalid("wave format"));
                }
                format = Some((hz, usize::from(channels), usize::from(bits / 8)));
            }
            b"data" => {
                let (hz, channels, width) = format.ok_or(Error::Invalid("missing wave format"))?;
                let stride = (channels * width) as u64;
                if len < stride || !len.is_multiple_of(stride) {
                    return Err(Error::Invalid("wave length"));
                }
                return Ok((hz, channels, width, position, len / stride));
            }
            _ => {}
        }
        position += len + (len & 1);
    }
    Err(Error::Invalid("missing wave data"))
}

pub(super) fn from_file(mut file: File, rate: u32, offset: u64, repeat: bool) -> Result<Stream> {
    let (hz, channels, width, data, frames) = header(&mut file)?;
    let ticks = offset.checked_mul(u64::from(hz)).ok_or(Error::Budget)?;
    let frame = ticks / u64::from(rate);
    let phase = (ticks % u64::from(rate)) as u32;
    if !repeat && frame >= frames {
        return Err(Error::Missing);
    }
    let past = if hz == rate {
        0
    } else if repeat {
        resample::HISTORY
    } else {
        frame.min(resample::HISTORY as u64) as usize
    };
    let start = (frame % frames + frames - past as u64 % frames) % frames;
    file.seek(SeekFrom::Start(data + start * (channels * width) as u64))?;
    let samples = Wave {
        file: BufReader::with_capacity(32 * 1024, file),
        data,
        frames,
        remaining: frames - start,
        channels,
        width,
        repeat,
    };
    Ok(resample::stream(samples, hz, rate, phase, past))
}

impl Iterator for Wave {
    type Item = [f32; 2];
    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            if !self.repeat {
                return None;
            }
            self.file.seek(SeekFrom::Start(self.data)).ok()?;
            self.remaining = self.frames;
        }
        let mut frame = [0; 8];
        self.file
            .read_exact(&mut frame[..self.width * self.channels])
            .ok()?;
        self.remaining -= 1;
        let sample = |i: usize| {
            let mut bytes = [0u8; 4];
            bytes[4 - self.width..].copy_from_slice(&frame[i..i + self.width]);
            i32::from_le_bytes(bytes) as f32 / 2147483648.
        };
        Some([sample(0), sample((self.channels - 1) * self.width)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn open(path: &Path, rate: u32, offset: u64, repeat: bool) -> Result<Stream> {
        from_file(File::open(path)?, rate, offset, repeat)
    }

    fn pcm(path: &Path, hz: u32, bits: u16, n: usize) {
        let width = (bits / 8) as usize;
        let size = (2 * width * n) as u32;
        let mut b = b"RIFF".to_vec();
        b.extend((size + 46).to_le_bytes());
        b.extend(b"WAVEJUNK\x01\0\0\0x\0fmt \x10\0\0\0\x01\0\x02\0");
        b.extend(hz.to_le_bytes());
        b.extend((hz * 2 * width as u32).to_le_bytes());
        b.extend((2 * width as u16).to_le_bytes());
        b.extend(bits.to_le_bytes());
        b.extend(b"data");
        b.extend(size.to_le_bytes());
        for i in 0..n {
            let x = (((i % 29) as i32 + 1) * 65536) + 256;
            for value in [x, -x] {
                b.extend(&value.to_le_bytes()[4 - width..]);
            }
        }
        std::fs::write(path, b).unwrap();
    }

    #[test]
    fn lossless_integer_input_and_strict_file_bounds() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("native.wav");
        for bits in [16, 24, 32] {
            pcm(&path, 48_000, bits, 3);
            let data: Vec<_> = open(&path, 48_000, 0, false).unwrap().collect();
            let first = if bits == 16 {
                [1. / 32768., -2. / 32768.]
            } else {
                [257. / 8388608., -257. / 8388608.]
            };
            assert_eq!(data.len(), 6);
            assert_eq!(data[..2], first);
            assert_eq!(
                open(&path, 48_000, 2, true)
                    .unwrap()
                    .take(6)
                    .collect::<Vec<_>>(),
                [&data[4..], &data[..4]].concat()
            );
            assert!(open(&path, 48_000, 3, false).is_err());
        }
        let mut b = std::fs::read(&path).unwrap();
        b.pop();
        std::fs::write(&path, b).unwrap();
        assert!(open(&path, 48_000, 0, true).is_err());
    }

    #[test]
    fn a_signed_package_must_opt_in_and_can_still_fall_back_to_raw_imports() {
        use crate::{
            catalog::Manifest, fixtures::Lab, library::Target, media::Request, store::Cancel,
        };
        use igmp_protocol::{Choice, Mode};
        use serde_json::json;

        let lab = Lab::new();
        let mut release = lab.release("test", 1, 0);
        let manifest: Manifest = serde_json::from_value(json!({
            "id":"test","revision":1,"save_version":0,"next":{"en":"Next","zh":"下一首"},
            "program":{"type":"playlist","tracks":["stereo"],"gap_ms":0,"background":""},
            "assets":{
                "stereo":{"format":"wave","source":{"type":"import","name":"song.wav"}},
                "old":{"format":"pcm","source":{"type":"import","name":"song.pcm"}}
            }
        }))
        .unwrap();
        assert!(manifest.validate(&release, &[]).is_err());
        release.required.push("wave-loops-1".into());
        manifest.validate(&release, &[]).unwrap();
        release.manifest = lab.blob(&serde_json::to_vec(&manifest).unwrap());
        let idx = lab.index(1, vec![release]);
        let cancel = Cancel::default();
        let package = lab
            .store
            .offer(&idx, &Default::default(), "test", Target::Play)
            .unwrap()
            .prepare(None, &cancel)
            .unwrap();
        let path = package.imports().join("song.wav");
        std::fs::write(package.imports().join("song.pcm"), [0, 64, 0, 64]).unwrap();
        let choices = [Choice::new("stereo", 1.), Choice::new("old", 1.)];
        let request = Request {
            choices: &choices,
            rate: 48_000,
            speed: 1.,
            offset: 0,
            mode: Mode::Loop,
            effects: false,
            bed: None,
        };
        let play = || {
            request
                .prepare(&package, false, &cancel, &mut Default::default())
                .unwrap()
        };
        assert_eq!(play().asset, "old");
        std::fs::write(&path, b"RIFFxxxxWAVE").unwrap();
        assert_eq!(play().pcm.frames(0, 1).next(), Some([0.5; 2]));
        pcm(&path, 44_100, 24, 100);
        let mut sound = play();
        assert_eq!(sound.asset, "stereo");
        let [l, r] = sound.pcm.frames(0, 1).next().unwrap();
        assert!(l > 0. && r == -l);
        assert_eq!(lab.store.stats().external, 0);

        // Two simultaneous lanes use one stereo stream even with different
        // gains. A different offset must start its own stream.
        let mut sources = super::super::WavePool::default();
        let mut left = request
            .prepare(&package, false, &cancel, &mut sources)
            .unwrap();
        let right_choices = [Choice::new("stereo", 0.4)];
        let mut right = Request {
            choices: &right_choices,
            ..request
        }
        .prepare(&package, false, &cancel, &mut sources)
        .unwrap();
        assert_eq!(right.gain, 0.4);
        assert_eq!(sources.len(), 1);
        let mut reference = open(&path, 48_000, 0, true).unwrap();
        let mut age = 0;
        for n in [200, 17, 4096] {
            let expected = reference.by_ref().take(n * 2).collect::<Vec<_>>();
            for lane in [&mut left, &mut right] {
                assert_eq!(
                    lane.pcm.frames(age, n).flatten().collect::<Vec<_>>(),
                    expected
                );
            }
            age += n as u64;
        }
        drop(left);
        assert_eq!(
            right.pcm.frames(age, 1).next(),
            Some([reference.next().unwrap(), reference.next().unwrap()])
        );
        let _ = Request {
            offset: 3,
            ..request
        }
        .prepare(&package, false, &cancel, &mut sources)
        .unwrap();
        assert_eq!(sources.len(), 2);
    }

    #[test]
    fn paired_shots_share_the_last_partial_block_but_never_loop() {
        use crate::media::{Format, Pcm, Request, WavePool};
        use igmp_protocol::{Choice, Mode};
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("bridge.wav");
        pcm(&path, 44_100, 24, 441);
        let choice = Choice::new("bridge", 0.2);
        let mut waves = WavePool::new();
        let mut start = |mode| {
            Request {
                choices: std::slice::from_ref(&choice),
                rate: 48_000,
                speed: 1.,
                offset: 0,
                mode,
                effects: false,
                bed: None,
            }
            .prepared_pcm(&path, Format::Wave, &choice, &mut waves)
            .unwrap()
            .0
        };
        let mut a = start(Mode::Shot);
        let mut b = start(Mode::Shot);
        let mut looping = start(Mode::Loop);
        assert!(matches!((&a, &b), (Pcm::Wave(l), Pcm::Wave(r)) if std::sync::Arc::ptr_eq(l,r)));
        assert_eq!(waves.len(), 2);
        drop(waves);
        let mut reference = open(&path, 48_000, 0, false).unwrap();
        for age in [0, 256, 480] {
            let expected = reference.by_ref().take(512).collect::<Vec<_>>();
            assert_eq!(a.frames(age, 256).flatten().collect::<Vec<_>>(), expected);
            assert_eq!(b.frames(age, 256).flatten().collect::<Vec<_>>(), expected);
        }
        assert_eq!(looping.frames(0, 512).count(), 512);
    }

    #[test]
    fn unmuted_file_loops_match_the_uninterrupted_position_across_wraps() {
        use crate::media::{Format, Request};
        use igmp_protocol::{Choice, Mode};
        let d = tempfile::tempdir().unwrap();
        let choice = Choice::new("water", 1.);
        for format in [Format::Wave, Format::Pcm, Format::Encoded] {
            let path = d.path().join("water.wav");
            if format == Format::Pcm {
                let raw: Vec<u8> = (0..331i16).flat_map(i16::to_le_bytes).collect();
                std::fs::write(&path, raw).unwrap();
            } else {
                pcm(
                    &path,
                    if format == Format::Wave {
                        44_100
                    } else {
                        48_000
                    },
                    16,
                    4800,
                );
            }
            let request = Request {
                choices: std::slice::from_ref(&choice),
                rate: 48_000,
                speed: 1.,
                offset: if format == Format::Encoded { 0 } else { 37 },
                mode: Mode::Loop,
                effects: true,
                bed: None,
            };
            let open = || request.open(&path, format, &choice).unwrap().0;
            let mut source = open();
            let mut reference = open();
            let expected: Vec<_> = reference.frames(0, 16_000).collect();
            assert_eq!(expected.len(), 16_000);
            assert_eq!(source.frames(0, 113).count(), 113);
            for age in [10233, 15511] {
                source.rejoin(age, request.rate).unwrap();
                let actual: Vec<_> = source.frames(age, 67).collect();
                assert_eq!(
                    actual,
                    expected[age as usize..][..67],
                    "{format:?} at {age}"
                );
            }
        }
    }

    #[test]
    fn last_lane_keeps_the_block_when_its_partner_fades_mid_render() {
        use super::super::{Pcm, WaveBlock};
        use std::sync::{Arc, Mutex};
        let samples: Vec<_> = (0..10).map(|i| [i as f32; 2]).collect();
        let block = Arc::new(Mutex::new(WaveBlock {
            input: Pcm::Buffer {
                samples: samples.clone(),
                cursor: 0,
                repeat: true,
            },
            age: None,
            samples: Vec::new(),
        }));
        let mut fading = Pcm::Wave(block.clone());
        let mut remaining = Pcm::Wave(block);
        assert_eq!(fading.frames(0, 6).next(), Some(samples[0]));
        drop(fading);
        assert_eq!(remaining.frames(0, 6).collect::<Vec<_>>(), samples[..6]);
        assert_eq!(remaining.frames(6, 4).collect::<Vec<_>>(), samples[6..]);
    }

    #[test]
    fn fractional_seek_and_wrap_match_continuous_stereo_at_both_mix_rates() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("loop.wav");
        for n in [3, 4410, 16391] {
            pcm(&path, 44_100, 24, n);
            for rate in [24_000, 48_000] {
                let baseline = open(&path, rate, 0, true)
                    .unwrap()
                    .take(110_000)
                    .collect::<Vec<_>>();
                for offset in [1, 17, 4799, 4800, 4801, 32039, 50109] {
                    let part = open(&path, rate, offset, true)
                        .unwrap()
                        .take(3000)
                        .collect::<Vec<_>>();
                    let i = 2 * offset as usize;
                    assert_eq!(part, baseline[i..i + 3000]);
                }
                let total = (n * rate as usize).div_ceil(44_100);
                assert_eq!(open(&path, rate, 0, false).unwrap().count(), total * 2);
                assert!(open(&path, rate, total as u64, false).is_err());
            }
        }
    }
}
