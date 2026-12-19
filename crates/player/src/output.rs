//! Platform interface. The callback consumes already mixed stereo frames.
//! A bounded return queue keeps buffer allocation and deallocation on the worker.
use crate::{Error, Result, media::resample::Converter};
use crossbeam_channel::{Receiver, Sender, bounded};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering},
    },
    thread::Thread,
};

pub const RATE: u32 = 48000;
/// Frames per mixer block at the native sample rate.
pub const BLOCK: usize = 2400;
// A normal OHAudio route can pull three 100 ms buffers during startup
// even when the driver ignores our preferred callback size. Keep the
// reserve bounded and leave other platforms' render-ahead unchanged.
const OHOS_BUFFERS: usize = 6;
pub(crate) const BUFFERS: usize = if cfg!(target_env = "ohos") {
    OHOS_BUFFERS
} else {
    4
};

pub trait Stream {
    fn pause(&self) -> Result<()>;
    fn resume(&self) -> Result<()>;
    /// Cumulative driver counter for backends without an underrun event.
    /// Only called by the owner when sampling diagnostics or closing a pipe.
    fn underflow_count(&self) -> Option<u32> {
        None
    }
}
pub type OpenDevice = Box<dyn FnMut(Reader) -> Result<Box<dyn Stream>> + Send>;

struct State {
    owner: Thread,
    failed: AtomicBool,
    drained: AtomicBool,
    quiet: AtomicBool,
    played: AtomicU64,
    missing: AtomicU64,
    max_callback_frames: AtomicUsize,
    underruns: AtomicU64,
    priority_denied: AtomicU64,
    volume: AtomicU8,
}
#[derive(Clone)]
pub struct Fault(Arc<State>);
impl Fault {
    /// CPAL reports certain recoverable errors even when the stream survives.
    pub fn underrun(&self) {
        self.0.underruns.fetch_add(1, Ordering::Relaxed);
    }
    pub fn priority_denied(&self) {
        self.0.priority_denied.fetch_add(1, Ordering::Relaxed);
    }
    pub fn signal(&self) {
        self.0.failed.store(true, Ordering::Release);
        self.0.owner.unpark();
    }
}
/// The platform owns this endpoint. It is never cloned or shared with a guest.
pub struct Reader {
    state: Arc<State>,
    rx: Receiver<Vec<f32>>,
    recycle: Sender<Vec<f32>>,
    current: Vec<f32>,
    cursor: usize,
    released: u64,
    filter: Option<Box<Converter>>,
    // Generic endpoints that do not negotiate a rate before their first fill.
    phase: u64,
    left: Option<[f32; 2]>,
    right: Option<[f32; 2]>,
}

impl Reader {
    /// Prepare the device clock before starting its callback. Keep any frames
    /// read ahead when a paused stream reopens on a different route.
    pub fn prepare_rate(&mut self, rate: u32) -> Result<()> {
        if !(8000..=384000).contains(&rate) {
            return Err(Error::Device);
        }
        if let Some(f) = &mut self.filter {
            f.retarget(rate);
        } else if rate != RATE {
            self.filter = Some(Box::new(Converter::new(RATE, rate, 0, 0)));
        }
        Ok(())
    }

    pub fn fault(&self) -> Fault {
        Fault(self.state.clone())
    }
    #[inline]
    fn pull(&mut self) -> Option<[f32; 2]> {
        if self.cursor == self.current.len() {
            let Ok(next) = self.rx.try_recv() else {
                return None;
            };
            self.current = next;
            self.cursor = 0;
        }
        let frame = [self.current[self.cursor], self.current[self.cursor + 1]];
        self.cursor += 2;
        if self.cursor == self.current.len() {
            let n = (self.cursor / 2) as u64;
            self.cursor = 0;
            let _ = self.recycle.try_send(std::mem::take(&mut self.current));
            self.released += n;
        }
        Some(frame)
    }
    #[inline]
    fn sample(&mut self, rate: u32) -> Option<[f32; 2]> {
        if rate == RATE {
            return self.pull();
        }
        if self.left.is_none() {
            self.left = self.pull();
        }
        let a = self.left?;
        if self.right.is_none() {
            self.right = self.pull();
        }
        let b = self.right.unwrap_or(a);
        let f = self.phase as f32 / rate as f32;
        let v = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
        self.phase += u64::from(RATE);
        while self.phase >= u64::from(rate) {
            self.phase -= u64::from(rate);
            self.left = self.right.take();
            if self.phase >= u64::from(rate) {
                self.right = self.pull();
            }
        }
        Some(v)
    }
    /// No simulation, file I/O, locks, user code or system callbacks in the loop.
    /// For surround devices only the front stereo pair is used.
    pub fn fill<T: Copy>(
        &mut self,
        out: &mut [T],
        rate: u32,
        channels: usize,
        convert: impl Fn(f32) -> T,
    ) {
        let zero = convert(0.);
        if channels == 0
            || !(8000..=384000).contains(&rate)
            || self.state.quiet.load(Ordering::Acquire)
        {
            out.fill(zero);
            return;
        }
        // This reader is the single writer. Sample actual requests, even
        // when the driver selected a different size from the requested one.
        let frames = out.len() / channels;
        if frames > self.state.max_callback_frames.load(Ordering::Relaxed) {
            self.state
                .max_callback_frames
                .store(frames, Ordering::Relaxed);
        }
        let volume = f32::from(self.state.volume.load(Ordering::Relaxed)) / 100.;
        let mut chunks = out.chunks_exact_mut(channels);
        let mut missing = 0;
        let mut filter = self.filter.take();
        for frame in chunks.by_ref() {
            let sample = match &mut filter {
                Some(f) => f.next(|| self.pull()),
                None => self.sample(rate),
            };
            if let Some([l, r]) = sample {
                if channels == 1 {
                    frame[0] = convert((l + r) * 0.5 * volume);
                } else {
                    frame[0] = convert(l * volume);
                    frame[1] = convert(r * volume);
                    frame[2..].fill(zero);
                }
            } else {
                frame.fill(zero);
                missing += 1;
            }
        }
        chunks.into_remainder().fill(zero);
        // A filter can read across a block boundary before the device hears
        // it. Never acknowledge those future frames as consumed.
        let buffered = filter.as_ref().map_or(0, |f| f.buffered());
        self.filter = filter;
        let played = self
            .released
            .saturating_sub(buffered.saturating_sub(self.cursor / 2) as u64);
        if played > self.state.played.load(Ordering::Relaxed) {
            self.state.played.store(played, Ordering::Release);
            self.state.owner.unpark();
        }
        if missing > 0 && !self.state.drained.load(Ordering::Acquire) {
            self.state.missing.fetch_add(missing, Ordering::Release);
        }
    }
}

/// Owned entirely by the render worker. Submitted buffers are not counted as
/// heard until the callback actually releases them into the recycle queue.
pub(crate) struct Pipe {
    state: Arc<State>,
    tx: Sender<Vec<f32>>,
    recycle: Receiver<Vec<f32>>,
    spare: Vec<Vec<f32>>,
    submitted: u64,
    stream: Option<Box<dyn Stream>>,
}
impl Pipe {
    pub fn new(volume: u8) -> (Self, Reader) {
        Self::with_capacity(volume, BUFFERS)
    }
    fn with_capacity(volume: u8, buffers: usize) -> (Self, Reader) {
        let (tx, rx) = bounded(buffers);
        let (back, recycle) = bounded(buffers);
        let state = Arc::new(State {
            owner: std::thread::current(),
            failed: false.into(),
            drained: false.into(),
            quiet: false.into(),
            played: 0.into(),
            missing: 0.into(),
            max_callback_frames: 0.into(),
            underruns: 0.into(),
            priority_denied: 0.into(),
            volume: volume.into(),
        });
        let reader = Reader {
            state: state.clone(),
            rx,
            recycle: back,
            current: Vec::new(),
            cursor: 0,
            released: 0,
            filter: None,
            phase: 0,
            left: None,
            right: None,
        };
        let spare = (0..buffers)
            .map(|_| Vec::with_capacity(2 * BLOCK))
            .collect();
        (
            Self {
                state,
                tx,
                recycle,
                spare,
                submitted: 0,
                stream: None,
            },
            reader,
        )
    }
    pub fn attach(&mut self, stream: Box<dyn Stream>) {
        self.stream = Some(stream);
    }
    pub fn reserve(&mut self) -> Option<Vec<f32>> {
        self.spare.pop().or_else(|| self.recycle.try_recv().ok())
    }
    pub fn send(&mut self, buffer: Vec<f32>) -> Result<()> {
        if buffer.is_empty() {
            self.spare.push(buffer);
            return Ok(());
        }
        let n = (buffer.len() / 2) as u64;
        self.tx.try_send(buffer).map_err(|_| Error::Device)?;
        self.submitted += n;
        Ok(())
    }
    pub fn consumed(&self) -> u64 {
        self.state.played.load(Ordering::Acquire)
    }
    pub fn queued(&self) -> u64 {
        self.submitted.saturating_sub(self.consumed())
    }
    pub fn underruns(&self) -> u64 {
        if let Some(count) = self.stream.as_ref().and_then(|s| s.underflow_count()) {
            // A repeat sample or a failed query must not double-count or
            // discard an earlier observation from this renderer.
            self.state
                .underruns
                .fetch_max(u64::from(count), Ordering::Relaxed);
        }
        self.state.underruns.load(Ordering::Relaxed)
    }
    pub fn priority_denied(&self) -> u64 {
        self.state.priority_denied.load(Ordering::Relaxed)
    }
    pub fn missing(&self) -> u64 {
        self.state.missing.load(Ordering::Acquire)
    }
    pub fn max_callback_frames(&self) -> usize {
        self.state.max_callback_frames.load(Ordering::Relaxed)
    }
    pub fn failed(&self) -> bool {
        self.state.failed.load(Ordering::Acquire)
    }
    pub fn drained(&self, yes: bool) {
        self.state.drained.store(yes, Ordering::Release);
    }
    pub fn volume(&self, v: u8) {
        self.state.volume.store(v.min(100), Ordering::Relaxed);
    }
    pub fn pause(&self) -> Result<()> {
        self.state.quiet.store(true, Ordering::Release);
        if let Some(s) = &self.stream {
            s.pause()?;
        }
        Ok(())
    }
    pub fn resume(&self) -> Result<()> {
        if let Some(s) = &self.stream {
            s.resume()?;
        }
        self.state.quiet.store(false, Ordering::Release);
        Ok(())
    }
}
impl Drop for Pipe {
    fn drop(&mut self) {
        self.state.quiet.store(true, Ordering::Release);
        drop(self.stream.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Deterministic callback bursts. The old phone logs establish the frame
    // totals, not the scheduling order. No sleeps or hardware are required.
    fn burst(buffers: usize, request: usize, serviced: usize, consecutive: usize) -> (u64, u64) {
        let (mut pipe, mut reader) = Pipe::with_capacity(100, buffers);
        let mut audio = vec![0.; request * 2];
        let top_up = |pipe: &mut Pipe| {
            while let Some(mut b) = pipe.reserve() {
                b.resize(2 * BLOCK, 0.25);
                pipe.send(b).unwrap();
            }
        };
        top_up(&mut pipe);
        for _ in 0..serviced {
            reader.fill(&mut audio, RATE, 2, |v| v);
            top_up(&mut pipe);
        }
        assert_eq!(pipe.missing(), 0);
        let mut zeros = 0;
        for _ in 0..consecutive {
            reader.fill(&mut audio, RATE, 2, |v| v);
            zeros += audio
                .as_chunks::<2>()
                .0
                .iter()
                .filter(|&&f| f == [0., 0.])
                .count();
        }
        assert_eq!(pipe.missing(), zeros as u64);
        assert_eq!(pipe.max_callback_frames(), request);
        (pipe.consumed(), pipe.missing())
    }

    #[test]
    fn harmony_bursts_do_not_exhaust_the_queue() {
        assert_eq!(burst(4, 4458, 1, 2), (12_000, 1374));
        assert_eq!(burst(4, 4458, 628, 2), (2_808_000, 540));
        for serviced in [1, 628] {
            assert_eq!(burst(OHOS_BUFFERS, BLOCK, serviced, 2).1, 0);
            assert_eq!(burst(OHOS_BUFFERS, 4458, serviced, 2).1, 0);
        }
        assert_eq!(burst(OHOS_BUFFERS, 4800, 0, 3).1, 0);
        assert!(burst(OHOS_BUFFERS, 4800, 0, 4).1 > 0);
    }

    #[test]
    fn renderer_underflows_are_cumulative_and_independent_of_queue_silence() {
        struct Device(std::cell::Cell<u32>);
        impl Stream for Device {
            fn pause(&self) -> Result<()> {
                Ok(())
            }
            fn resume(&self) -> Result<()> {
                Ok(())
            }
            fn underflow_count(&self) -> Option<u32> {
                let step = self.0.get();
                self.0.set(step + 1);
                [Some(2), Some(2), None, Some(3)][step as usize]
            }
        }
        let (mut p, mut r) = Pipe::new(100);
        p.attach(Box::new(Device(0.into())));
        for n in [2, 2, 2, 3] {
            assert_eq!(p.underruns(), n);
        }
        assert_eq!(p.missing(), 0);
        for count in [100, 200, 50] {
            r.fill(&mut vec![0.; count * 2], RATE, 2, |v| v);
        }
        assert_eq!(p.max_callback_frames(), 200);
        assert_eq!(p.missing(), 350);
    }

    #[test]
    fn submitted_is_not_played_and_pause_does_not_drain() {
        let (mut p, mut r) = Pipe::new(50);
        let mut block = p.reserve().unwrap();
        block.extend([0.8, -0.8, 0.2, -0.2]);
        p.send(block).unwrap();
        assert_eq!(p.queued(), 2);
        assert_eq!(p.consumed(), 0);
        let mut out = [0f32; 2];
        p.pause().unwrap();
        r.fill(&mut out, 48000, 2, |v| v);
        assert_eq!(p.consumed(), 0);
        p.resume().unwrap();
        r.fill(&mut out, 48000, 2, |v| v);
        assert_eq!(out, [0.4, -0.4]);
        assert_eq!(p.consumed(), 0);
        r.fill(&mut out, 48000, 2, |v| v);
        assert_eq!(out, [0.1, -0.1]);
        assert_eq!(p.consumed(), 2);
        r.fill(&mut out, 48000, 2, |v| v);
        assert_eq!(p.missing(), 1);
        p.drained(true);
        r.fill(&mut out, 48000, 2, |v| v);
        assert_eq!(p.missing(), 1);
    }
    #[test]
    fn device_filter_preserves_treble_through_partial_buffers_and_pause() {
        let (mut p, mut r) = Pipe::new(100);
        let tone = |i: usize| (std::f64::consts::TAU * 18_500. * i as f64 / 48_000.).sin() as f32;
        for block in 0..4 {
            let mut buf = p.reserve().unwrap();
            for i in 0..1200 {
                let v = tone(block * 1200 + i);
                buf.extend([v, -v]);
            }
            p.send(buf).unwrap();
        }
        r.prepare_rate(44_100).unwrap();
        let mut samples = [0.; 4410 * 2];
        for (i, out) in samples.chunks_mut(194).enumerate() {
            if i == 13 {
                let played = p.consumed();
                p.pause().unwrap();
                let mut quiet = [1.; 16];
                r.fill(&mut quiet, 44100, 2, |v| v);
                assert_eq!(quiet, [0.; 16]);
                assert_eq!(p.consumed(), played);
                r.prepare_rate(44_100).unwrap();
                p.resume().unwrap();
            }
            r.fill(out, 44100, 2, |v| v);
        }
        assert_eq!(p.consumed(), 4800);
        assert_eq!(p.missing(), 0);
        for (i, &[l, r]) in samples
            .as_chunks::<2>()
            .0
            .iter()
            .enumerate()
            .take(4300)
            .skip(100)
        {
            let expected = (std::f64::consts::TAU * 18_500. * i as f64 / 44_100.).sin() as f32;
            assert!((l - expected).abs() < 0.001 && r == -l);
        }
    }

    #[test]
    fn device_rate_changes_keep_filter_lookahead_and_do_not_acknowledge_it_early() {
        let (mut p, mut r) = Pipe::new(100);
        let mut buf = p.reserve().unwrap();
        for i in 0..96 {
            buf.extend([i as f32 / 100.; 2]);
        }
        p.send(buf).unwrap();
        assert!(r.prepare_rate(0).is_err());
        r.prepare_rate(96_000).unwrap();
        r.fill(&mut [0.; 4 * 40], 96_000, 2, |v| v);
        assert_eq!(p.consumed(), 40);
        r.prepare_rate(RATE).unwrap();
        let mut tail = [0.; 56 * 2];
        r.fill(&mut tail, RATE, 2, |v| v);
        for (i, frame) in tail.as_chunks::<2>().0.iter().enumerate() {
            assert_eq!(*frame, [(i + 40) as f32 / 100.; 2]);
        }
        assert_eq!(p.queued(), 0);
        assert_eq!(p.missing(), 0);
    }

    #[test]
    fn callbacks_span_block_boundaries_even_at_another_device_rate() {
        let (mut p, mut r) = Pipe::new(100);
        for samples in [[0., 0., 0.25, 0.25], [0.5, 0.5, 0.75, 0.75]] {
            let mut buf = p.reserve().unwrap();
            buf.extend(samples);
            p.send(buf).unwrap();
        }
        let mut out = [0f32; 8];
        for part in out.chunks_mut(3) {
            r.fill(part, 96000, 1, |v| v);
        }
        assert_eq!(out, [0., 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.75]);
        assert_eq!(p.consumed(), 4);
    }
}
