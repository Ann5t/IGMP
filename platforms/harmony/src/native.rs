//! Small, synchronous UI-thread entry points. No JS handles cross into Rust.
use crate::{assets::Library, audio, host::Host};
use igmp_player::transport::{Command, Controls};
use std::{
    cell::RefCell,
    ffi::{CString, c_char},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::{Arc, Mutex},
};

thread_local! { static HOST: RefCell<Option<Host>> = const { RefCell::new(None) }; }
static INTERRUPT: Mutex<Option<Controls>> = Mutex::new(None);

fn with_host<T>(fallback: T, f: impl FnOnce(&mut Host) -> T) -> T {
    catch_unwind(AssertUnwindSafe(|| {
        HOST.with_borrow_mut(|h| h.as_mut().map(f))
    }))
    .ok()
    .flatten()
    .unwrap_or(fallback)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn igmp_init(path: *const u8, len: usize, zh: i32) -> i32 {
    if path.is_null() || !(1..=4096).contains(&len) {
        return -1;
    }
    // SAFETY: N-API copies the directory to a buffer valid until return.
    let Ok(s) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(path, len) }) else {
        return -1;
    };
    let dir = Path::new(s);
    if !dir.is_absolute() {
        return -1;
    }
    catch_unwind(|| {
        HOST.with_borrow_mut(|slot| {
            if slot.is_some() {
                return 0;
            }
            let Some(key) = option_env!("IGMP_OHOS_KEY") else {
                return -2;
            };
            let Ok(store) = igmp_client::source::bundled(dir, Arc::new(Library), key, false) else {
                return -3;
            };
            let Ok(host) = Host::open(store, audio::output(), zh != 0) else {
                return -4;
            };
            *INTERRUPT.lock().unwrap() = Some(host.owner.controls());
            *slot = Some(host);
            0
        })
    })
    .unwrap_or(-5)
}
#[unsafe(no_mangle)]
extern "C" fn igmp_interrupt() {
    if let Ok(guard) = INTERRUPT.lock()
        && let Some(tx) = guard.as_ref()
    {
        tx.send(Command::Interrupt);
    }
}
#[unsafe(no_mangle)]
extern "C" fn igmp_shutdown() {
    if let Ok(mut guard) = INTERRUPT.lock() {
        *guard = None;
    }
    HOST.with_borrow_mut(|slot| {
        slot.take();
    });
}
#[unsafe(no_mangle)]
extern "C" fn igmp_action(code: i32) -> i32 {
    with_host(0, |h| i32::from(h.dispatch(code)))
}
#[unsafe(no_mangle)]
extern "C" fn igmp_insets(left: f32, top: f32, right: f32, bottom: f32) -> i32 {
    with_host(0, |h| i32::from(h.surface.insets(left, top, right, bottom)))
}
#[unsafe(no_mangle)]
extern "C" fn igmp_touch(k: i32, x: f32, y: f32) -> i32 {
    with_host(0, |h| i32::from(h.surface.touch(k, x, y)))
}
#[unsafe(no_mangle)]
extern "C" fn igmp_events() -> *mut c_char {
    with_host(std::ptr::null_mut(), |h| {
        CString::new(h.take_events()).map_or(std::ptr::null_mut(), CString::into_raw)
    })
}
#[unsafe(no_mangle)]
unsafe extern "C" fn igmp_free(text: *mut c_char) {
    // SAFETY: called exactly once per non-null igmp_events allocation.
    if !text.is_null() {
        drop(unsafe { CString::from_raw(text) });
    }
}
#[unsafe(no_mangle)]
extern "C" fn igmp_delay() -> i32 {
    with_host(-1, |h| h.surface.delay())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn igmp_frame(
    w: u32,
    h: u32,
    scale: f32,
    out: *mut u8,
    len: usize,
    reset: i32,
) -> i32 {
    if out.is_null() || len > isize::MAX as usize {
        return -1;
    }
    // SAFETY: cached, exclusively owned RGBA pixels remain live for this frame.
    let pixels = unsafe { std::slice::from_raw_parts_mut(out, len) };
    with_host(-1, |ui| ui.surface.render(w, h, scale, pixels, reset != 0))
}
