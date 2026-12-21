//! Decode on a preparation / render worker only. Very long tracks stream.
//! Raw loop positions are defined on the session clock, independent of I/O blocks.
use crate::{
    Error, Result,
    catalog::{Format, Source},
    library::Package,
    store::Cancel,
};
use igmp_protocol::{Bed, Choice, Mode, Text, Trim};
use rodio::{
    Decoder, Source as _,
    conversions::{ChannelCountConverter, SampleRateConverter},
};
use std::{
    collections::{BTreeMap, btree_map::Entry},
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::{Arc, Mutex},
};

pub(crate) mod resample;
mod score;
mod wave;

const PCM_RATE: u32 = 24000;
// Protect a single selection from a chain of corrupt files. Missing paths do
// not count. There is no session-wide limit on tracks, time, or requests.
const MAX_DECODES_PER_REQUEST: usize = 8;
type Stream = Box<dyn Iterator<Item = f32> + Send>;

/// Shared seek and pre-roll for file-backed and synthesized PCM.
fn source_position(
    hz: u32,
    rate: u32,
    frames: u64,
    offset: u64,
    repeat: bool,
) -> Result<(u64, u32, usize)> {
    if rate == 0 || frames == 0 {
        return Err(Error::Invalid("source clock"));
    }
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
    Ok((start, phase, past))
}

pub(crate) type WavePool = BTreeMap<(String, u64, bool), Arc<Mutex<WaveBlock>>>;

pub(crate) struct WaveBlock {
    input: Pcm,
    age: Option<u64>,
    samples: Vec<[f32; 2]>,
}

pub(crate) struct Sound {
    pub pcm: Pcm,
    pub gain: f32,
    pub low_pass_hz: Option<u16>,
    pub asset: String,
    pub title: Text,
}
pub(crate) struct LoopSource {
    file: File,
    format: Format,
    offset: u64,
    speed: f32,
}
pub(crate) enum Pcm {
    Wave(Arc<Mutex<WaveBlock>>),
    Stream {
        input: Stream,
        first: Option<[f32; 2]>,
        source: Option<Box<LoopSource>>,
    },
    Raw(Box<Raw>),
    Buffer {
        samples: Vec<[f32; 2]>,
        cursor: usize,
        repeat: bool,
    },
}
impl Pcm {
    fn stream(mut input: Stream, source: Option<Box<LoopSource>>) -> Result<Self> {
        let first = [
            input.next().ok_or(Error::Missing)?,
            input.next().ok_or(Error::Missing)?,
        ];
        Ok(Self::Stream {
            input,
            first: Some(first),
            source,
        })
    }
    pub fn skip_muted(&mut self, frames: u64) {
        if let Self::Buffer {
            samples, cursor, ..
        } = self
        {
            *cursor = (*cursor + (frames % samples.len() as u64) as usize) % samples.len();
        }
    }
    /// Seek only when sound is restored, never once per silent deadline.
    pub fn rejoin(&mut self, age: u64, rate: u32) -> Result<()> {
        match self {
            Self::Raw(raw) => {
                let offset = raw.offset;
                *raw = Raw::new(
                    raw.file.try_clone()?,
                    rate,
                    offset.saturating_add(age),
                    true,
                )?;
                raw.offset = offset;
            }
            Self::Stream {
                input,
                first,
                source: Some(src),
            } => {
                let mut file = src.file.try_clone()?;
                file.rewind()?;
                let offset = src.offset.saturating_add(age);
                *input = match src.format {
                    Format::Wave => wave::from_file(file, rate, offset, true)?,
                    Format::Score => score::from_file(file, rate, offset, true)?,
                    _ => loop_stream(file, rate, src.speed, age)?,
                };
                *first = None;
            }
            _ => {}
        }
        Ok(())
    }
    pub fn heap_bytes(&self) -> usize {
        match self {
            Self::Wave(block) => block.lock().unwrap().input.heap_bytes(),
            Self::Stream {
                source: Some(src), ..
            } if src.format == Format::Score => score::BUDGET,
            Self::Stream { .. } => 1024 * 1024,
            Self::Raw(_) => 16384,
            Self::Buffer { samples, .. } => samples.capacity() * 8,
        }
    }
    pub fn frames(&mut self, age: u64, len: usize) -> impl Iterator<Item = [f32; 2]> + '_ {
        enum Frames<'a> {
            Direct(&'a mut Pcm),
            Cached(&'a [[f32; 2]]),
            Shared(std::sync::MutexGuard<'a, WaveBlock>),
        }
        let mut source = match self {
            Self::Wave(wave) => {
                if Arc::strong_count(wave) == 1 {
                    // A fading partner may have consumed this block before it was dropped.
                    let block = Arc::get_mut(wave).unwrap().get_mut().unwrap();
                    if block.age == Some(age) {
                        Frames::Cached(&block.samples)
                    } else {
                        Frames::Direct(&mut block.input)
                    }
                } else {
                    let mut block = wave.lock().unwrap();
                    if block.age != Some(age) {
                        let WaveBlock { input, samples, .. } = &mut *block;
                        samples.clear();
                        samples.reserve(len);
                        samples.extend(std::iter::from_fn(|| input.frame()).take(len));
                        block.age = Some(age);
                    }
                    Frames::Shared(block)
                }
            }
            pcm => Frames::Direct(pcm),
        };
        (0..len).map_while(move |i| match &mut source {
            Frames::Direct(pcm) => pcm.frame(),
            Frames::Cached(samples) => samples.get(i).copied(),
            Frames::Shared(block) => block.samples.get(i).copied(),
        })
    }
    #[inline]
    pub fn frame(&mut self) -> Option<[f32; 2]> {
        match self {
            Self::Wave(_) => unreachable!("synchronized streams are read by block"),
            Self::Stream { input, first, .. } => first
                .take()
                .or_else(|| Some([input.next()?, input.next()?])),
            Self::Raw(raw) => raw.frame(),
            Self::Buffer {
                samples,
                cursor,
                repeat,
            } => {
                if *cursor >= samples.len() && *repeat {
                    *cursor = 0;
                }
                let v = samples.get(*cursor)?;
                *cursor += 1;
                Some(*v)
            }
        }
    }
}
/// Fixed memory, including for several-minute user loops. In the 48 kHz
/// output path midpoint samples interpolate across the loop seam as well.
pub(crate) struct Raw {
    offset: u64,
    file: File,
    block: [u8; 8192],
    filled: usize,
    pos: usize,
    a: Option<f32>,
    b: Option<f32>,
    double: bool,
    half: bool,
    repeat: bool,
}
impl Raw {
    fn new(mut file: File, rate: u32, offset: u64, repeat: bool) -> Result<Box<Self>> {
        let bytes = file.metadata()?.len();
        if bytes < 2 || !bytes.is_multiple_of(2) || !matches!(rate, 24000 | 48000) {
            return Err(Error::Invalid("raw size or rate"));
        }
        let double = rate == 2 * PCM_RATE;
        let start = if double { offset / 2 } else { offset };
        if !repeat && start >= bytes / 2 {
            return Err(Error::Missing);
        }
        file.seek(SeekFrom::Start((start % (bytes / 2)) * 2))?;
        let mut stream = Box::new(Self {
            offset,
            file,
            block: [0; 8192],
            filled: 0,
            pos: 0,
            a: None,
            b: None,
            double,
            half: double && offset % 2 == 1,
            repeat,
        });
        stream.a = stream.next();
        stream.b = stream.next();
        if stream.a.is_none() {
            return Err(Error::Missing);
        }
        Ok(stream)
    }
    fn next(&mut self) -> Option<f32> {
        if self.pos == self.filled {
            self.pos = 0;
            self.filled = self.file.read(&mut self.block).ok()?;
            if self.filled == 0 && self.repeat {
                self.file.rewind().ok()?;
                self.filled = self.file.read(&mut self.block).ok()?;
            }
            if self.filled == 0 {
                return None;
            }
            if self.filled % 2 == 1 {
                self.file
                    .read_exact(&mut self.block[self.filled..=self.filled])
                    .ok()?;
                self.filled += 1;
            }
        }
        let p = self.pos;
        self.pos += 2;
        Some(i16::from_le_bytes([self.block[p], self.block[p + 1]]) as f32 / 32768.)
    }
    #[inline]
    fn frame(&mut self) -> Option<[f32; 2]> {
        let a = self.a?;
        let v = if self.half {
            (a + self.b.unwrap_or(a)) * 0.5
        } else {
            a
        };
        if self.half || !self.double {
            self.a = self.b;
            self.b = self.next();
        }
        self.half = self.double && !self.half;
        Some([v; 2])
    }
}

fn decode(path: &Path, rate: u32, speed: f32, offset: u64, track: bool) -> Result<Stream> {
    let mut decoder = Decoder::try_from(File::open(path)?).map_err(|_| Error::Invalid("codec"))?;
    if offset != 0 {
        decoder
            .try_seek(std::time::Duration::from_secs_f64(
                offset as f64 * speed as f64 / f64::from(rate),
            ))
            .map_err(|_| Error::Invalid("seek"))?;
    }
    // Long musical tracks should preserve the upper band at a different
    // mix rate. Keep the short, pitch-shifted effects on their own path.
    let hz = decoder.sample_rate().get();
    let channels = decoder.channels();
    if track && speed == 1. && hz != rate && (8000..=192000).contains(&hz) && channels.get() <= 2 {
        let mut stereo = ChannelCountConverter::new(decoder, channels, 2.try_into().unwrap());
        let frames = std::iter::from_fn(move || Some([stereo.next()?, stereo.next()?]));
        return Ok(resample::stream(frames, hz, rate, 0, 0));
    }
    convert(decoder, rate, speed)
}

fn loop_stream(mut file: File, rate: u32, speed: f32, age: u64) -> Result<Stream> {
    // Seek the same verified file on wrap. Never retain a long ambience
    // recording as a second, fully expanded PCM copy.
    let create = |file: File| {
        let bytes = file.metadata()?.len();
        Decoder::builder()
            .with_data(BufReader::new(file))
            .with_byte_len(bytes)
            .build_looped()
            .map_err(|_| Error::Invalid("loop codec"))
    };
    if age == 0 {
        return convert(create(file)?, rate, speed);
    }
    let duration = Decoder::try_from(file.try_clone()?)
        .ok()
        .and_then(|decoder| decoder.total_duration())
        .filter(|d| !d.is_zero());
    file.rewind()?;
    let mut decoder = create(file.try_clone()?)?;
    if let Some(duration) = duration {
        let hz = u128::from(decoder.sample_rate().get());
        let output = (rate as f32 / speed).round() as u128;
        let length = (duration.as_secs_f64() * hz as f64).round() as u128;
        // Seek inside the target frame. Rounding its left edge to whole
        // nanoseconds can put the decoder one frame behind after unmuting.
        let frame = (u128::from(age) * hz / output.max(1)) % length.max(1);
        let offset = std::time::Duration::from_secs_f64((frame as f64 + 0.5) / hz as f64);
        if decoder.try_seek(offset).is_err() {
            // Some codecs do not support seeking. Restart without decoding
            // the full muted interval on the render thread.
            file.rewind()?;
            decoder = create(file)?;
        }
    }
    convert(decoder, rate, speed)
}

fn convert(decoder: impl rodio::Source + Send + 'static, rate: u32, speed: f32) -> Result<Stream> {
    if decoder.channels().get() > 8 || !(8000..=192000).contains(&decoder.sample_rate().get()) {
        return Err(Error::Invalid("audio format"));
    }
    let output_rate = ((rate as f32 / speed).round() as u32)
        .try_into()
        .map_err(|_| Error::Invalid("speed"))?;
    // The first Vorbis packet may decode to an empty span. A per-span
    // adapter then never advances the source. Keep one continuous resampler
    // for the whole fixed-format track (including across packet boundaries).
    let input_rate = decoder.sample_rate();
    let channels = decoder.channels();
    let converted = SampleRateConverter::new(decoder, input_rate, output_rate, channels);
    Ok(Box::new(ChannelCountConverter::new(
        converted,
        channels,
        2.try_into().unwrap(),
    )))
}
fn short(path: &Path, rate: u32, speed: f32, seconds: u32) -> Result<Vec<[f32; 2]>> {
    let mut data = decode(path, rate, speed, 0, false)?;
    let mut samples = Vec::new();
    while let (Some(l), Some(r)) = (data.next(), data.next()) {
        if samples.len() >= (rate * seconds) as usize {
            return Err(Error::Budget);
        }
        if !l.is_finite() || !r.is_finite() {
            return Err(Error::Invalid("sample"));
        }
        samples.push([l, r]);
    }
    if samples.is_empty() {
        return Err(Error::Missing);
    }
    Ok(samples)
}

fn trim(samples: &mut [[f32; 2]], rate: u32, trim: Trim, gain: f32) {
    let peak = samples
        .iter()
        .flatten()
        .map(|v| v.abs())
        .fold(0f32, f32::max);
    let scale = gain.min(trim.ceiling / peak.max(1e-6));
    let start = (trim.attack_ms * rate / 1000).max(1) as f32;
    let end = (trim.release_ms * rate / 1000).max(1) as f32;
    let last = samples.len() - 1;
    for (i, v) in samples.iter_mut().enumerate() {
        let fade_in = if trim.attack_ms == 0 {
            1.
        } else {
            i as f32 / start
        };
        let fade_out = if trim.release_ms == 0 {
            1.
        } else {
            (last - i) as f32 / end
        };
        let factor = scale * fade_in.min(fade_out).min(1.);
        *v = v.map(|x| x * factor);
    }
}

/// A small number of decoded clips are combined once, not every game tick.
fn assemble(b: &Bed, clips: &[(Vec<[f32; 2]>, f32)], offset: u64) -> Result<Pcm> {
    let n = b.length as usize;
    let join = b.join as usize;
    let mut out = vec![[0f32; 2]; n];
    let mut cost = 0;
    for (i, &start) in b.starts.iter().enumerate() {
        let (clip, gain) = &clips[i % clips.len()];
        cost += clip.len();
        if cost > 48_000_000 {
            return Err(Error::Budget);
        }
        let mut p = start as usize;
        for v in clip {
            out[p][0] += v[0] * gain;
            out[p][1] += v[1] * gain;
            p += 1;
            if p == n {
                p = 0
            }
        }
    }
    let mut peak = 0f32;
    let mut power = 0f64;
    for &s in out.as_flattened() {
        peak = peak.max(s.abs());
        power += f64::from(s) * f64::from(s);
    }
    let rms = (power / (n * 2) as f64).sqrt() as f32;
    let scale = (b.target_rms / rms.max(1e-6))
        .min(b.ceiling / peak.max(1e-6))
        .min(1.);
    for i in 0..join {
        let t = i as f32 / join as f32;
        for c in 0..2 {
            out[i][c] = out[n - join + i][c] * (1. - t) + out[i][c] * t;
        }
    }
    out.truncate(n - join);
    for v in out.as_flattened_mut() {
        *v *= scale
    }
    Ok(Pcm::Buffer {
        cursor: (offset % out.len() as u64) as usize,
        samples: out,
        repeat: true,
    })
}

pub(crate) struct Request<'a> {
    pub choices: &'a [Choice],
    pub rate: u32,
    pub speed: f32,
    pub offset: u64,
    pub mode: Mode,
    pub effects: bool,
    pub bed: Option<&'a Bed>,
}
impl Request<'_> {
    /// First use available media. Only initial preparation can make a blocking
    /// transfer and it tries a single external primary before local previews.
    pub fn prepare(
        &self,
        package: &Package,
        initial: bool,
        cancel: &Cancel,
        waves: &mut WavePool,
    ) -> Result<Sound> {
        let mut clips = Vec::new();
        let mut chosen = None;
        let mut tried_remote = false;
        let mut opening_error = None;
        let mut attempts = 0;
        'sources: for fetch in [false, true] {
            if fetch && (!initial || chosen.is_some()) {
                break;
            }
            for c in self.choices {
                cancel.check()?;
                if attempts == MAX_DECODES_PER_REQUEST {
                    // Keep any usable clips that are already prepared.
                    break 'sources;
                }
                let asset = package.asset(&c.asset)?;
                if fetch {
                    match asset.source {
                        Source::Object { .. } if !tried_remote => tried_remote = true,
                        Source::Library { .. } => {}
                        _ => continue,
                    }
                }
                if chosen.is_some() && asset.format != Format::Encoded {
                    break;
                }
                let (path, format) = match package.resolve_media(&c.asset, fetch, cancel) {
                    Ok(path) => path,
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    Err(Error::Missing) => continue,
                    Err(e) => {
                        // Keep looking for playable alternatives. On the first
                        // track, report the actual failure only if none worked.
                        if initial {
                            opening_error.get_or_insert(e);
                        }
                        continue;
                    }
                };
                attempts += 1;
                let title = asset.title.clone();
                if self.bed.is_some() && asset.format == Format::Encoded {
                    if let Ok(clip) = short(&path, self.rate, self.speed, 10) {
                        clips.push((clip, c.gain));
                        chosen.get_or_insert((c.asset.clone(), title));
                        if clips.len() >= 3 {
                            break;
                        }
                    }
                    continue;
                }
                let opened = self.prepared_pcm(&path, format, c, waves);
                if let Ok((pcm, gain)) = opened {
                    return Ok(Sound {
                        pcm,
                        gain,
                        low_pass_hz: c.low_pass_hz,
                        asset: c.asset.clone(),
                        title,
                    });
                }
            }
        }
        cancel.check()?;
        if let (Some((asset, title)), Some(bed)) = (chosen, self.bed) {
            return Ok(Sound {
                pcm: assemble(bed, &clips, self.offset)?,
                gain: 1.,
                low_pass_hz: None,
                asset,
                title,
            });
        }
        Err(opening_error.unwrap_or(Error::Missing))
    }
    fn wave_compatible(&self, c: &Choice) -> bool {
        self.speed == 1. && self.bed.is_none() && c.trim.is_none()
    }

    fn prepared_pcm(
        &self,
        path: &Path,
        fmt: Format,
        c: &Choice,
        waves: &mut WavePool,
    ) -> Result<(Pcm, f32)> {
        if !matches!(fmt, Format::Wave | Format::Score)
            || self.mode == Mode::Track
            || self.effects
            || !self.wave_compatible(c)
        {
            return self.open(path, fmt, c);
        }
        let wave = match waves.entry((c.asset.clone(), self.offset, self.mode == Mode::Loop)) {
            Entry::Occupied(e) => e.get().clone(),
            Entry::Vacant(e) => {
                let (input, _) = self.open(path, fmt, c)?;
                e.insert(Arc::new(Mutex::new(WaveBlock {
                    input,
                    age: None,
                    samples: Vec::new(),
                })))
                .clone()
            }
        };
        Ok((Pcm::Wave(wave), c.gain))
    }
    fn open(&self, path: &Path, fmt: Format, c: &Choice) -> Result<(Pcm, f32)> {
        let repeat = self.mode == Mode::Loop;
        let loop_file = |file: &File| -> Result<_> {
            Ok(if repeat && (self.effects || fmt == Format::Score) {
                Some(Box::new(LoopSource {
                    file: file.try_clone()?,
                    format: fmt,
                    offset: self.offset,
                    speed: self.speed,
                }))
            } else {
                None
            })
        };
        match fmt {
            Format::Wave | Format::Score => {
                if !self.wave_compatible(c) {
                    return Err(Error::Incompatible);
                }
                let file = File::open(path)?;
                let source = loop_file(&file)?;
                let input = if fmt == Format::Score {
                    score::from_file(file, self.rate, self.offset, repeat)?
                } else {
                    wave::from_file(file, self.rate, self.offset, repeat)?
                };
                Ok((Pcm::stream(input, source)?, c.gain))
            }
            Format::Pcm | Format::Prepared => {
                if (fmt == Format::Pcm && (self.speed != 1. || self.bed.is_some()))
                    || c.trim.is_some()
                {
                    return Err(Error::Incompatible);
                }
                Ok((
                    Pcm::Raw(Raw::new(File::open(path)?, self.rate, self.offset, repeat)?),
                    c.gain,
                ))
            }
            Format::Encoded
                if self.mode == Mode::Track
                    || (self.effects
                        && self.offset == 0
                        && c.trim.is_none()
                        && self.bed.is_none()) =>
            {
                let mut source = None;
                let input = if repeat {
                    let file = File::open(path)?;
                    source = loop_file(&file)?;
                    loop_stream(file, self.rate, self.speed, 0)?
                } else {
                    decode(
                        path,
                        self.rate,
                        self.speed,
                        self.offset,
                        self.mode == Mode::Track,
                    )?
                };
                Ok((Pcm::stream(input, source)?, c.gain))
            }
            Format::Encoded => {
                let mut samples = short(path, self.rate, self.speed, 30)?;
                let gain = if let Some(ramp) = c.trim {
                    trim(&mut samples, self.rate, ramp, c.gain);
                    1.
                } else {
                    c.gain
                };
                if !repeat && self.offset >= samples.len() as u64 {
                    return Err(Error::Missing);
                }
                let cursor = (self.offset % samples.len() as u64) as usize;
                Ok((
                    Pcm::Buffer {
                        samples,
                        cursor,
                        repeat,
                    },
                    gain,
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_loop_interpolates_over_end_and_honours_offset() {
        let mut tmp = tempfile::tempfile().unwrap();
        use std::io::Write;
        for v in [0i16, 8192, 16384] {
            tmp.write_all(&v.to_le_bytes()).unwrap()
        }
        let mut raw = Raw::new(tmp, 48000, 3, true).unwrap();
        let got: Vec<_> = (0..7).map(|_| raw.frame().unwrap()[0]).collect();
        assert_eq!(got, [0.375, 0.5, 0.25, 0., 0.125, 0.25, 0.375]);
    }
    #[test]
    fn long_effects_stream_and_wrap_without_a_pcm_copy() {
        // Mono, signed 16-bit, 31s. This exceeds the decoded shot limit.
        const FRAMES: u32 = 31 * PCM_RATE;
        const BYTES: u32 = FRAMES * 2;
        let mut wave = Vec::with_capacity(44 + BYTES as usize);
        wave.extend_from_slice(b"RIFF");
        wave.extend((36 + BYTES).to_le_bytes());
        wave.extend_from_slice(b"WAVEfmt ");
        wave.extend(16u32.to_le_bytes());
        wave.extend(1u16.to_le_bytes()); // PCM
        wave.extend(1u16.to_le_bytes()); // one channel
        wave.extend(PCM_RATE.to_le_bytes());
        wave.extend((PCM_RATE * 2).to_le_bytes());
        wave.extend(2u16.to_le_bytes());
        wave.extend(16u16.to_le_bytes());
        wave.extend_from_slice(b"data");
        wave.extend(BYTES.to_le_bytes());
        wave.extend(8192i16.to_le_bytes());
        wave.resize(44 + BYTES as usize, 0);
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("long.wav");
        std::fs::write(&path, wave).unwrap();
        let choice = Choice::new("test", 0.8);
        for mode in [Mode::Shot, Mode::Loop] {
            let request = Request {
                choices: std::slice::from_ref(&choice),
                rate: PCM_RATE,
                speed: 1.0,
                offset: 0,
                mode,
                effects: true,
                bed: None,
            };
            let (mut pcm, gain) = request.open(&path, Format::Encoded, &choice).unwrap();
            assert!(matches!(pcm, Pcm::Stream { .. }));
            assert_eq!(gain, 0.8);
            assert_eq!(pcm.frame(), Some([0.25; 2]));
            for _ in 1..FRAMES {
                assert_eq!(pcm.frame(), Some([0.; 2]));
            }
            assert_eq!(pcm.frame(), (mode == Mode::Loop).then_some([0.25; 2]));
        }
    }
    #[test]
    fn transient_trim_leaves_no_step_at_either_edge() {
        let mut pcm = vec![[1., -1.]; 2400];
        trim(
            &mut pcm,
            24000,
            Trim {
                ceiling: 0.08,
                attack_ms: 3,
                release_ms: 15,
            },
            0.2,
        );
        assert_eq!(pcm[0], [0.; 2]);
        assert_eq!(pcm[2399], [0.; 2]);
        assert_eq!(pcm[100], [0.08, -0.08]);
    }
}
