//! The renderer borrows a stable callback context until Release completes.
//! No locks, decoding, filesystem or ArkTS calls on the write callback.
use igmp_player::{
    Error, Result,
    output::{BLOCK, Fault, OpenDevice, RATE, Reader, Stream},
};
use std::{cell::UnsafeCell, ffi::c_void, ptr::NonNull};

unsafe extern "C" {
    fn igmp_audio_open(context: *mut c_void, renderer: *mut *mut c_void, block: i32) -> i32;
    fn igmp_audio_underflows(renderer: *mut c_void) -> i64;
    fn igmp_audio_pause(renderer: *mut c_void) -> i32;
    fn igmp_audio_resume(renderer: *mut c_void) -> i32;
    fn igmp_audio_close(renderer: *mut c_void) -> i32;
}

struct Feed {
    reader: UnsafeCell<Reader>,
    fault: Fault,
}

struct Native {
    renderer: NonNull<c_void>,
    context: NonNull<Feed>,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn igmp_fill(context: *mut Feed, out: *mut i16, samples: usize) {
    // SAFETY: OHAudio runs one write callback at a time per renderer. The
    // bridge supplies a writable, aligned S16LE stereo buffer for this call.
    unsafe {
        let audio = std::slice::from_raw_parts_mut(out, samples);
        (*(*context).reader.get()).fill(audio, RATE, 2, crate::pcm16);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn igmp_lost(context: *mut Feed) {
    // SAFETY: error notification touches only the independent atomic signal.
    unsafe { (*context).fault.signal() };
}

impl Stream for Native {
    fn underflow_count(&self) -> Option<u32> {
        // SAFETY: the owner holds the renderer until Drop. A negative result
        // means the system counter could not be sampled.
        u32::try_from(unsafe { igmp_audio_underflows(self.renderer.as_ptr()) }).ok()
    }
    fn pause(&self) -> Result<()> {
        // SAFETY: the playback owner serializes all operations.
        match unsafe { igmp_audio_pause(self.renderer.as_ptr()) } {
            0 => Ok(()),
            _ => Err(Error::Device),
        }
    }
    fn resume(&self) -> Result<()> {
        // SAFETY: same renderer, not yet released.
        match unsafe { igmp_audio_resume(self.renderer.as_ptr()) } {
            0 => Ok(()),
            _ => Err(Error::Device),
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        // SAFETY: only reclaim the context after OHAudio stops using it.
        // If release fails, prefer losing this allocation to a stale pointer.
        unsafe {
            if igmp_audio_close(self.renderer.as_ptr()) == 0 {
                drop(Box::from_raw(self.context.as_ptr()));
            }
        }
    }
}

pub fn output() -> OpenDevice {
    Box::new(|reader| {
        let context = NonNull::from(Box::leak(Box::new(Feed {
            fault: reader.fault(),
            reader: UnsafeCell::new(reader),
        })));
        let mut renderer = std::ptr::null_mut();
        // SAFETY: pointer is stable across moves of Native and owned until Drop.
        let result =
            unsafe { igmp_audio_open(context.as_ptr().cast(), &mut renderer, BLOCK as i32) };
        let Some(renderer) = NonNull::new(renderer) else {
            // SAFETY: no renderer was created, so no callback owns this pointer.
            unsafe { drop(Box::from_raw(context.as_ptr())) };
            return Err(Error::Device);
        };
        let stream = Native { renderer, context };
        if result != 0 {
            return Err(Error::Device);
        }
        Ok(Box::new(stream))
    })
}
