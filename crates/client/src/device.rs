//! CPAL owns the native stream. All decisions and decoding run upstream.
use cpal::{
    SampleFormat,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use igmp_player::{
    Error, Result,
    output::{OpenDevice, Reader, Stream},
};
use std::{
    cell::RefCell,
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    time::Duration,
};

struct Native(cpal::Stream);
impl Stream for Native {
    fn pause(&self) -> Result<()> {
        self.0.pause().map_err(|_| Error::Device)
    }
    fn resume(&self) -> Result<()> {
        self.0.play().map_err(|_| Error::Device)
    }
}

/// The decoder and already queued samples survive a hardware restart.
/// Ownership moves only when the device destroys its data callback.
struct Feed {
    reader: Option<Reader>,
    parked: Option<SyncSender<Reader>>,
}
impl Feed {
    fn reader(&mut self) -> &mut Reader {
        self.reader
            .as_mut()
            .expect("reader lives until callback destruction")
    }
}
impl Drop for Feed {
    fn drop(&mut self) {
        if let (Some(send), Some(reader)) = (&self.parked, self.reader.take()) {
            let _ = send.try_send(reader);
        }
    }
}

fn connect<T>(
    device: cpal::Device,
    config: cpal::StreamConfig,
    mut source: Feed,
    muted: bool,
) -> Result<cpal::Stream>
where
    T: cpal::SizedSample + cpal::FromSample<f32> + Copy,
{
    #[cfg(target_os = "linux")]
    let config = cpal::StreamConfig {
        buffer_size: cpal::BufferSize::Fixed(config.sample_rate / 20),
        ..config
    };
    let rate = config.sample_rate;
    let channels = config.channels as usize;
    source.reader().prepare_rate(rate)?;
    let fault = source.reader().fault();
    let stream = device
        .build_output_stream(
            config,
            move |out: &mut [T], _| {
                source.reader().fill(out, rate, channels, T::from_sample);
                if muted {
                    out.fill(T::from_sample(0.));
                }
            },
            move |e| match e.kind() {
                cpal::ErrorKind::Xrun => fault.underrun(),
                cpal::ErrorKind::RealtimeDenied => fault.priority_denied(),
                _ => fault.signal(),
            },
            None,
        )
        .map_err(|_| Error::Device)?;
    stream.play().map_err(|_| Error::Device)?;
    Ok(stream)
}

fn start(feed: Feed, muted: bool) -> Result<cpal::Stream> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or(Error::Device)?;
    let cfg = device.default_output_config().map_err(|_| Error::Device)?;
    match cfg.sample_format() {
        SampleFormat::F32 => connect::<f32>(device, cfg.into(), feed, muted),
        SampleFormat::I16 => connect::<i16>(device, cfg.into(), feed, muted),
        SampleFormat::I32 => connect::<i32>(device, cfg.into(), feed, muted),
        SampleFormat::U16 => connect::<u16>(device, cfg.into(), feed, muted),
        SampleFormat::F64 => connect::<f64>(device, cfg.into(), feed, muted),
        _ => Err(Error::Device),
    }
}

/// AAudio can report an underrun each time a paused stream resumes. On
/// Android close the endpoint while paused and reselect the active route
/// before consuming the rest of the *same* partially played block.
struct Reopen {
    stream: RefCell<Option<cpal::Stream>>,
    send: SyncSender<Reader>,
    parked: Receiver<Reader>,
    muted: bool,
}
impl Stream for Reopen {
    fn pause(&self) -> Result<()> {
        drop(self.stream.borrow_mut().take());
        Ok(())
    }
    fn resume(&self) -> Result<()> {
        let mut slot = self.stream.borrow_mut();
        if slot.is_none() {
            let reader = self
                .parked
                .recv_timeout(Duration::from_millis(200))
                .map_err(|_| Error::Device)?;
            let source = Feed {
                reader: Some(reader),
                parked: Some(self.send.clone()),
            };
            *slot = Some(start(source, self.muted)?);
        }
        Ok(())
    }
}

/// Muting happens only at the final device boundary for playback checks.
pub fn output(muted: bool) -> OpenDevice {
    output_with_policy(muted, cfg!(target_os = "android"))
}
pub fn output_with_policy(muted: bool, reopen: bool) -> OpenDevice {
    Box::new(move |reader| {
        if reopen {
            let (send, parked) = sync_channel(1);
            let source = Feed {
                reader: Some(reader),
                parked: Some(send.clone()),
            };
            Ok(Box::new(Reopen {
                stream: RefCell::new(Some(start(source, muted)?)),
                send,
                parked,
                muted,
            }))
        } else {
            Ok(Box::new(Native(start(
                Feed {
                    reader: Some(reader),
                    parked: None,
                },
                muted,
            )?)))
        }
    })
}
