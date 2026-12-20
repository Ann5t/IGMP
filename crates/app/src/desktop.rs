//! Thin desktop host. The shared controller owns the entire playback session.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use igmp_client::{
    binding::{Bridge, SystemAction},
    device, source,
    view::Player,
};
use igmp_player::transport::Controller;
use slint::ComponentHandle;
use std::{env, ffi::OsString, path::PathBuf};

#[cfg(any(windows, target_os = "linux"))]
mod media;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod ui {
    pub use igmp_client::view::Player as Lab;
    pub const TRAY_CLASS: windows_sys::core::PCWSTR = windows_sys::core::w!("IgmpSoundscapeTray");
    pub fn restored(view: &Lab) {
        view.invoke_action(14, false);
    }
}
#[derive(Default)]
struct Options {
    library: Option<PathBuf>,
    data: Option<PathBuf>,
    objects: Vec<PathBuf>,
    offline: bool,
    muted: bool,
    english: bool,
}
fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Options, &'static str> {
    let mut args = args.into_iter();
    let mut o = Options::default();
    while let Some(a) = args.next() {
        let mut path = || {
            args.next()
                .filter(|v| !v.is_empty() && !v.to_string_lossy().starts_with("--"))
                .map(PathBuf::from)
                .ok_or("missing path")
        };
        match a.to_str() {
            Some("--data") => o.data = Some(path()?),
            Some("--library") => o.library = Some(path()?),
            Some("--objects") => o.objects.push(path()?),
            Some("--offline") => o.offline = true,
            Some("--muted") => o.muted = true,
            Some("--en") => o.english = true,
            _ => {
                return Err(
                    "usage: igmp [--library DIR] [--data DIR] [--offline] [--objects DIR] [--muted] [--en]",
                );
            }
        }
    }
    Ok(o)
}
fn home() -> Option<PathBuf> {
    #[cfg(windows)]
    let root = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let root = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    root.map(|p| p.join("IGMP").join("player-v1"))
}

fn system(action: SystemAction) {
    let target = match action {
        SystemAction::Open(url) if url.starts_with("https://") => OsString::from(url),
        SystemAction::Import(path) if path.is_dir() => match path.canonicalize() {
            Ok(p) => p.into_os_string(),
            Err(_) => return,
        },
        _ => return,
    };
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let wide: Vec<u16> = target.encode_wide().chain([0]).collect();
        // No command interpreter. The pointer is valid through the synchronous call.
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                windows_sys::core::w!("open"),
                wide.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = std::thread::Builder::new()
            .name("igmp-link".into())
            .spawn(move || {
                let viewer = if cfg!(target_os = "macos") {
                    "open"
                } else {
                    "xdg-open"
                };
                let _ = std::process::Command::new(viewer).arg(target).status();
            });
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args = parse(env::args_os().skip(1))?;
    #[cfg(windows)]
    let use_tray = args.data.is_none() && !args.muted;
    #[cfg(windows)]
    if use_tray && tray::restore_existing(args.offline)? {
        return Ok(());
    }
    let data = args.data.or_else(home).ok_or("no data directory")?;
    let store = source::configure(&data, args.library.as_deref(), args.offline, args.objects)?;
    let view = Player::new()?;
    let bridge = Bridge::default();
    let updates = bridge.clone();
    #[cfg(any(windows, target_os = "linux"))]
    let (publisher, listener) = media::channel();
    let mut controller =
        Controller::start(store, device::output(args.muted), !args.english, move |s| {
            #[cfg(any(windows, target_os = "linux"))]
            publisher.update(&s);
            updates.publish(s)
        })?;
    bridge.attach(&view, controller.controls(), system);
    #[cfg(windows)]
    let tray = use_tray.then(|| tray::Tray::open(&view)).flatten();
    #[cfg(windows)]
    view.set_tray(tray.is_some());
    #[cfg(windows)]
    let media = tray
        .as_ref()
        .and_then(|t| listener.start(controller.controls(), t.hwnd as usize).ok());
    #[cfg(target_os = "linux")]
    let media = listener.start(controller.controls()).ok();
    let result = if view.get_tray() {
        let hide = bridge.clone();
        view.window().on_close_requested(move || {
            if hide
                .snapshot()
                .is_some_and(|s| s.keep_open && s.current.is_some())
            {
                hide.suspend(true);
            } else {
                let _ = slint::quit_event_loop();
            }
            slint::CloseRequestResponse::HideWindow
        });
        view.show().and_then(|_| slint::run_event_loop_until_quit())
    } else {
        view.run()
    };
    bridge.detach();
    controller.close();
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(job) = media {
        let _ = job.join();
    }
    result?;
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("IGMP: {e}");
        #[cfg(all(windows, not(debug_assertions)))]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
            let msg = format!("IGMP could not start.\n{e}\0")
                .encode_utf16()
                .collect::<Vec<_>>();
            // The public release has no console. Keep this buffer alive until the dialog closes.
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    msg.as_ptr(),
                    windows_sys::core::w!("IGMP"),
                    MB_ICONERROR,
                );
            }
        }
        std::process::exit(1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launch_is_silent_until_requested_and_takes_only_explicit_paths() {
        let options = parse(
            [
                "--objects",
                "one",
                "--objects",
                "two",
                "--offline",
                "--data",
                "sample",
            ]
            .map(Into::into),
        )
        .unwrap();
        assert_eq!(
            options.objects,
            [PathBuf::from("one"), PathBuf::from("two")]
        );
        assert!(options.library.is_none() && options.offline);
        assert!(parse(["--library", "--muted"].map(Into::into)).is_err());
        assert!(parse(["--unrecognized".into()]).is_err());
    }
}
