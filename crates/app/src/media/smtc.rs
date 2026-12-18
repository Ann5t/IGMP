//! The tray's hidden, process-owned top-level HWND lives until after shutdown.
//! No keyboard hook and no media player or decoder owned by Windows.
use super::{Listener, Now};
use igmp_player::transport::{Command, Controls};
use windows::{
    Foundation::TypedEventHandler,
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls as Smtc,
        SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs as ButtonArgs,
    },
    Win32::{
        Foundation::HWND,
        System::WinRT::{
            ISystemMediaTransportControlsInterop, RO_INIT_MULTITHREADED, RoInitialize,
            RoUninitialize,
        },
    },
    core::{HSTRING, Result, factory},
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: run() only creates the guard after successful initialization
        // on this thread and drops all WinRT objects first.
        unsafe { RoUninitialize() }
    }
}

struct Session {
    api: Smtc,
    token: i64,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.api.RemoveButtonPressed(self.token);
        let _ = self.api.SetPlaybackStatus(MediaPlaybackStatus::Closed);
        let _ = self.api.SetIsEnabled(false);
    }
}
impl Session {
    fn connect(hwnd: usize, send: impl Fn(Command) + Send + Sync + 'static) -> Result<Self> {
        let factory: ISystemMediaTransportControlsInterop = factory::<Smtc, _>()?;
        // SAFETY: the desktop host joins this thread before destroying its HWND.
        let api: Smtc = unsafe { factory.GetForWindow(HWND(hwnd as _))? };
        api.SetIsEnabled(false)?;
        api.SetIsPlayEnabled(true)?;
        api.SetIsPauseEnabled(true)?;
        api.SetIsNextEnabled(true)?;
        api.SetIsStopEnabled(true)?;
        let handler = TypedEventHandler::<Smtc, ButtonArgs>::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                let action = match args.Button()? {
                    Button::Play => Command::Play,
                    Button::Pause => Command::Pause,
                    Button::Next => Command::Next,
                    Button::Stop => Command::Stop,
                    _ => return Ok(()),
                };
                send(action);
            }
            Ok(())
        });
        let token = api.ButtonPressed(&handler)?;
        Ok(Self { api, token })
    }

    fn update(&self, prev: &Now, now: &Now) -> Result<()> {
        if !now.active {
            if prev.active {
                self.api.SetPlaybackStatus(MediaPlaybackStatus::Stopped)?;
                self.api.SetIsEnabled(false)?;
            }
            return Ok(());
        }
        if !prev.active || prev.track != now.track {
            let display = self.api.DisplayUpdater()?;
            display.SetType(MediaPlaybackType::Music)?;
            let music = display.MusicProperties()?;
            music.SetTitle(&HSTRING::from(now.title.as_str()))?;
            let artist = if now.artist.is_empty() {
                &now.soundscape
            } else {
                &now.artist
            };
            music.SetArtist(&HSTRING::from(artist.as_str()))?;
            music.SetAlbumTitle(&HSTRING::from(now.soundscape.as_str()))?;
            display.Update()?;
        }
        if !prev.active {
            self.api.SetIsEnabled(true)?;
        }
        if !prev.active || prev.playing != now.playing {
            self.api.SetPlaybackStatus(if now.playing {
                MediaPlaybackStatus::Playing
            } else {
                MediaPlaybackStatus::Paused
            })?;
        }
        Ok(())
    }
}

pub(super) fn run(listener: Listener, controls: Controls, hwnd: usize) -> Result<()> {
    // SAFETY: this private thread is new and has no previous COM apartment.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    let mut last = Now::default();
    let mut session = None;
    while let Some(now) = listener.next() {
        if session.is_none() && now.active {
            let tx = controls.clone();
            session = Some(Session::connect(hwnd, move |action| tx.send(action))?);
        }
        if let Some(s) = &session {
            s.update(&last, &now)?;
        }
        last = now;
    }
    Ok(())
}

/// Exercise the actual Windows broker without opening an audio device, showing a
/// window or sending global keystrokes. Only this process's unique ID is a target.
#[cfg(feature = "windows-media-tests")]
#[test]
fn owned_session_receives_remote_controls() -> Result<()> {
    use std::{
        ptr::null_mut,
        sync::mpsc,
        time::{Duration, Instant},
    };
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
    use windows_sys::{
        Win32::UI::{
            Shell::SetCurrentProcessExplicitAppUserModelID,
            WindowsAndMessaging::{CreateWindowExW, DestroyWindow},
        },
        core::w,
    };
    let id = format!("IGMP.Listening.Test.{}", std::process::id());
    let wide: Vec<_> = id.encode_utf16().chain([0]).collect();
    // SAFETY: dedicated test process, NUL-terminated id/class and a hidden
    // standard STATIC window on the test thread. All optional handles are null.
    let hwnd = unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
        assert_eq!(SetCurrentProcessExplicitAppUserModelID(wide.as_ptr()), 0);
        CreateWindowExW(
            0,
            w!("STATIC"),
            w!("IGMP Transport Test"),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    assert!(!hwnd.is_null());
    let _apartment = Apartment;
    struct TestWindow(windows_sys::Win32::Foundation::HWND);
    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: created above, destroyed once on its owning thread.
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    let _window = TestWindow(hwnd);
    let (send, recv) = mpsc::channel();
    let session = Session::connect(hwnd as usize, move |action| {
        let _ = send.send(action);
    })?;
    let playing = Now {
        active: true,
        playing: true,
        track: 1,
        title: "Transport check".into(),
        soundscape: "IGMP".into(),
        ..Now::default()
    };
    session.update(&Now::default(), &playing)?;
    assert!(session.api.IsEnabled()?);
    assert_eq!(session.api.PlaybackStatus()?, MediaPlaybackStatus::Playing);
    assert_eq!(
        session.api.DisplayUpdater()?.MusicProperties()?.Title()?,
        "Transport check"
    );
    let manager = Manager::RequestAsync()?.join()?;
    let end = Instant::now() + Duration::from_secs(5);
    let own = loop {
        let sessions = manager.GetSessions()?;
        if let Some(s) = sessions
            .into_iter()
            .find(|s| s.SourceAppUserModelId().is_ok_and(|a| a == id.as_str()))
        {
            break s;
        }
        assert!(Instant::now() < end, "own session did not register");
        std::thread::sleep(Duration::from_millis(75));
    };
    let button = || {
        recv.recv_timeout(Duration::from_secs(3))
            .expect("media callback")
    };
    assert!(own.TryPauseAsync()?.join()?);
    assert!(matches!(button(), Command::Pause));
    let paused = Now {
        playing: false,
        ..playing.clone()
    };
    session.update(&playing, &paused)?;
    assert!(own.TryPlayAsync()?.join()?);
    assert!(matches!(button(), Command::Play));
    session.update(&paused, &playing)?;
    assert!(own.TrySkipNextAsync()?.join()?);
    assert!(matches!(button(), Command::Next));
    assert!(own.TryStopAsync()?.join()?);
    assert!(matches!(button(), Command::Stop));
    session.update(&playing, &Now::default())?;
    assert!(!session.api.IsEnabled()?);
    Ok(())
}
