#[cfg(windows)]
pub const TRAY_CLASS: windows_sys::core::PCWSTR = windows_sys::core::w!("IgmpTray16");
#[cfg(windows)]
pub fn restored(_: &Lab) {}
use super::*;
use slint::ComponentHandle;
include!("view.rs");
fn watch_assets(view: slint::Weak<Lab>) {
    if let Some(w) = view.upgrade() {
        let n = igmp_core::assets::display_status();
        w.set_progress(n);
        if (1..=100).contains(&n) {
            slint::Timer::single_shot(Duration::from_secs(1), move || watch_assets(view));
        }
    }
}
pub fn launch(tx: mpsc::Sender<Cmd>, rx: Receiver<Cmd>) -> Result<()> {
    let offline = std::env::args().any(|a| a == "--offline");
    #[cfg(windows)]
    if !profile::lab() && crate::tray::restore_existing(offline)? {
        return Ok(());
    }
    let window = Lab::new()?;
    window.set_background_mode(profile::read("background") != Some(0));
    window.set_autostart(profile::read("autostart") == Some(1));
    window.set_zh(!std::env::args().any(|x| x == "--en") && profile::read("zh") != Some(0));
    window.set_version(env!("CARGO_PKG_VERSION").into());
    window.set_license_text(include_str!("../../../LICENSE").into());
    window.set_accepted(profile::lab() || profile::read("notice-v1") == Some(1));
    window.set_offline(offline);
    if !profile::lab() {
        restore_rules(&window, profile::rules().into());
        window.set_nature(profile::read("nature") != Some(0));
        if let Some(v) = profile::read("music-percent").filter(|v| matches!(v, 25 | 50 | 75 | 100))
        {
            window.set_music_percent(v.into());
        }
    }
    let smoke = std::env::args().any(|x| x == "--ui-lab");
    let weak = window.as_weak();
    let worker = std::thread::spawn(move || {
        // Ambient planning can emit identical world snapshots several times per second.
        let last_world = std::cell::Cell::new(None);
        let notify = |value: i32| {
            if value >= 1000 && last_world.replace(Some(value)) == Some(value) {
                return;
            }
            let _ = weak.upgrade_in_event_loop(move |w| {
                if value >= 800 {
                    w.set_suspend_effects(!w.window().is_visible() || w.window().is_minimized());
                }
                if (800..=802).contains(&value) {
                    w.set_game_error(value == 802);
                    if value != 802 {
                        w.set_remix_mode(value == 801);
                    }
                    return;
                }
                if value >= 1000 {
                    set_world(&w, value);
                    return;
                }
                w.set_phase(value);
                if smoke && matches!(value, 5 | 6) {
                    let _ = slint::quit_event_loop();
                }
            });
        };
        let title = |path: &std::path::Path| {
            let text = match path.to_str() {
                Some(s) if s.starts_with("S10 ") => s.to_owned(),
                _ => display_title(path).to_owned(),
            };
            let _ = weak.upgrade_in_event_loop(move |w| set_title(&w, text));
        };
        if let Err(e) = run(rx, &notify, &title, 1200000, false) {
            eprintln!("{e}");
            notify(6);
        }
    });
    #[cfg(windows)]
    let tray = (!profile::lab())
        .then(|| crate::tray::Tray::open(&window))
        .flatten();
    #[cfg(windows)]
    window.set_tray(tray.is_some());
    let control = tx.clone();
    let watcher = window.as_weak();
    let start = watcher.clone();
    slint::Timer::single_shot(Duration::from_millis(400), move || watch_assets(start));
    window.on_action(move |code, quick| {
        if (36..=39).contains(&code) {
            let _ = profile::store(
                if code < 38 { "background" } else { "autostart" },
                (code % 2) as u8,
            );
            return;
        }
        if code == 35 {
            if let Some(view) = watcher.upgrade()
                && view.get_tray()
            {
                let _ = view.hide();
            }
            return;
        }
        if code == 30 || code == 31 {
            let _ = profile::store("zh", u8::from(code == 31));
            return;
        }
        if code == 33 {
            let _ = slint::quit_event_loop();
            return;
        }
        if code == 32 || code == 34 {
            if code == 32 {
                let ok = profile::store("notice-v1", 1).is_ok();
                if let Some(w) = watcher.upgrade() {
                    w.set_accepted(ok);
                    w.set_save_error(!ok);
                }
                if !ok {
                    return;
                }
            }
            let _ = control.send(Cmd::Prepare);
            let view = watcher.clone();
            slint::Timer::single_shot(Duration::from_millis(400), move || watch_assets(view));
            if code == 32 && std::env::args().any(|x| x == "--play") {
                let _ = control.send(Cmd::Play(1200000));
            }
            return;
        }
        if !profile::lab() && profile::read("notice-v1") != Some(1) {
            return;
        }
        if matches!(code, 11 | 12) {
            let _ = profile::store("nature", u8::from(code == 11));
        }
        if matches!(code, 21..=24) {
            let level = ((code - 20) * 25) as u8;
            let _ = control.send(Cmd::Music(level));
            let _ = profile::store("music-percent", level);
            return;
        }
        if code == 8 {
            if let Ok(root) = profile::root() {
                let dir = root.join("music");
                if std::fs::create_dir_all(&dir).is_ok() {
                    let _ = std::process::Command::new(if cfg!(windows) {
                        "explorer.exe"
                    } else if cfg!(target_os = "macos") {
                        "open"
                    } else {
                        "xdg-open"
                    })
                    .arg(dir)
                    .spawn();
                }
            }
            return;
        }
        if (100..280).contains(&code) {
            if !profile::lab() {
                let _ = profile::store("rules", (code - 100) as u8);
            }
            if !igmp_core::assets::pending() {
                let view = watcher.clone();
                slint::Timer::single_shot(Duration::from_millis(350), move || watch_assets(view));
            }
            let _ = control.send(Cmd::Rules((code - 100) as u8));
            return;
        }
        let cmd = match code {
            40 | 41 => Cmd::Game(code == 41),
            11 | 12 => Cmd::Ambient(code == 11),
            2 => Cmd::Pause,
            3 => Cmd::Next,
            _ => Cmd::Play(if quick { 10000 } else { 1200000 }),
        };
        let _ = control.send(cmd);
    });
    if !profile::lab()
        && window.get_accepted()
        && (window.get_autostart() || std::env::args().any(|a| a == "--play"))
    {
        window.invoke_action(1, false);
    }
    if std::env::args().any(|a| a == "--scene-lab") {
        // Run with an isolated app data directory. Never change system volume.
        window.window().set_minimized(true);
        tx.send(Cmd::Music(2))?;
        tx.send(Cmd::Ambient(false))?;
        window.invoke_action(1, false);
        for (seconds, action) in [(20, 41), (42, 2), (45, 1), (58, 40), (80, 33)] {
            let weak = window.as_weak();
            slint::Timer::single_shot(Duration::from_secs(seconds), move || {
                if let Some(w) = weak.upgrade() {
                    w.invoke_action(action, false);
                }
            });
        }
    }
    if std::env::args().any(|a| a == "--music-lab") {
        window.window().set_minimized(true);
        window.set_rate(2);
        window.invoke_action(210, false);
        window.invoke_action(1, false);
        slint::Timer::single_shot(Duration::from_secs(19), || {
            let _ = slint::quit_event_loop();
        });
    }
    if std::env::args().any(|a| a == "--nature-lab") {
        window.window().set_minimized(true);
        window.invoke_action(1, false);
        slint::Timer::single_shot(Duration::from_secs(36), || {
            let _ = slint::quit_event_loop();
        });
    }
    if std::env::args().any(|x| x == "--remix-lab") {
        window.set_zh(true);
        window.set_s10(true);
        window.set_expanded(true);
        let stop = 16
            + std::env::var("IGMP_REMIX_SECONDS")
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(4)
                .clamp(4, 7200);
        for (sec, code) in [
            (0, 41),
            (4, 2),
            (6, 1),
            (8, 3),
            (12, 40),
            (16, 41),
            (stop, 2),
        ] {
            let v = window.as_weak();
            slint::Timer::single_shot(Duration::from_secs(sec), move || {
                if let Some(v) = v.upgrade() {
                    eprintln!(
                        "smoke t={sec} phase={} remix={} title={}",
                        v.get_phase(),
                        v.get_remix_mode(),
                        v.get_track()
                    );
                    v.invoke_action(code, false);
                }
            });
        }
        slint::Timer::single_shot(Duration::from_secs(stop + 2), || {
            let _ = slint::quit_event_loop();
        });
    }
    if smoke {
        window.set_quick(true);
        window.window().set_minimized(true);
        window.invoke_action(1, true);
        slint::Timer::single_shot(Duration::from_secs(40), || {
            let _ = slint::quit_event_loop();
        });
    }
    let result = if window.get_tray() {
        let weak = window.as_weak();
        window.window().on_close_requested(move || {
            if !weak.upgrade().is_some_and(|v| {
                v.get_accepted()
                    && v.get_background_mode()
                    && (v.get_active() || v.get_phase() == 4)
            }) {
                let _ = slint::quit_event_loop();
            }
            slint::CloseRequestResponse::HideWindow
        });
        window
            .show()
            .and_then(|_| slint::run_event_loop_until_quit())
    } else {
        window.run()
    };
    let _ = tx.send(Cmd::Exit);
    worker.join().map_err(|_| "control thread stopped")?;
    result?;
    Ok(())
}

#[cfg(test)]
mod screen_tests {
    use super::*;
    use slint::platform::{Platform, WindowAdapter, software_renderer::MinimalSoftwareWindow};
    use std::rc::Rc;

    struct Headless(Rc<MinimalSoftwareWindow>, Rc<std::cell::Cell<u64>>);
    impl Platform for Headless {
        fn duration_since_start(&self) -> Duration {
            Duration::from_millis(self.1.get())
        }

        fn create_window_adapter(
            &self,
        ) -> std::result::Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn titles_cover_music_only() {
        for line in include_str!("../../core/src/pools.tsv").lines() {
            let mut fields = line.split_whitespace().skip(1);
            if fields.next().unwrap().parse::<u8>().unwrap() < 12 {
                let id = fields.next().unwrap();
                assert_ne!(display_title(id.as_ref()), id);
            }
        }
        assert_eq!(display_title("private/My Song.ogg".as_ref()), "My Song");
    }

    #[test]
    fn responsive_session() {
        let window = MinimalSoftwareWindow::new(Default::default());
        let clock = Rc::new(std::cell::Cell::new(0));
        slint::platform::set_platform(Box::new(Headless(window.clone(), clock.clone()))).unwrap();
        let view = Lab::new().unwrap();
        view.set_license_text(include_str!("../../../LICENSE").into());
        view.show().unwrap();
        view.set_track("Sweden".into());
        view.set_phase(7);
        for (w, h) in [(1366, 768), (740, 360), (900, 1200), (390, 844)] {
            window.set_size(slint::PhysicalSize::new(w, h));
            view.set_mobile(w.min(h) < 600);
            for state in [
                "notice", "player", "settings", "about", "license", "s10", "volume", "remix",
                "noon", "night", "rain", "storm", "dawn",
            ] {
                view.set_phase(0);
                view.set_remix_mode(state == "remix");
                let (code, expected) = match state {
                    "noon" => (1000, 0),
                    "night" => (1020, 2),
                    "rain" => (1001, 4),
                    "storm" => (1022, 5),
                    "dawn" => (1030, 3),
                    "remix" => (1002, 6),
                    _ => (1010, 1),
                };
                set_world(&view, code);
                assert_eq!(view.get_visual(), expected);
                slint::platform::update_timers_and_animations();
                view.set_track(
                    if state == "remix" {
                        "S10   Jazz / Disco / Disco"
                    } else {
                        "Sweden"
                    }
                    .into(),
                );
                view.set_phase(7);

                view.set_accepted(state != "notice");
                view.set_about(matches!(state, "about" | "license"));
                view.set_reading_license(state == "license");
                view.set_expanded(matches!(state, "settings" | "s10"));
                view.set_s10(state == "s10");
                view.set_volume(state == "volume");
                slint::platform::update_timers_and_animations();
                view.set_visible_controls(state == "player");
                if state != "player" && std::env::var_os("IGMP_TEST_SNAPSHOTS").is_none() {
                    continue;
                }
                let shot = window.take_snapshot().unwrap();
                assert_eq!((shot.width(), shot.height()), (w, h));
                assert!(view.get_active());
                if state == "player" {
                    use slint::platform::{PointerEventButton, WindowEvent};
                    let key = if w.min(h) < 600 { 48. } else { 60. };
                    let bottom = if w.min(h) < 600 {
                        46.
                    } else if h > w {
                        84.
                    } else {
                        22.
                    };
                    let position = slint::LogicalPosition::new(
                        w as f32 / 2. + key + 18.,
                        h as f32 - bottom - key / 2. - 6.,
                    );
                    let button = PointerEventButton::Left;
                    window.dispatch_event(WindowEvent::PointerPressed { position, button });
                    window.dispatch_event(WindowEvent::PointerReleased { position, button });
                    assert!(view.get_expanded(), "settings button at {w}");
                }
                if state != "remix" {
                    assert_eq!(view.get_track(), "Sweden");
                }
                if let Some(dir) = std::env::var_os("IGMP_TEST_SNAPSHOTS") {
                    std::fs::create_dir_all(&dir).unwrap();
                    let file = std::fs::File::create(
                        std::path::PathBuf::from(dir).join(format!("{w}-{state}.png")),
                    )
                    .unwrap();
                    let mut encoder = png::Encoder::new(file, w, h);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder
                        .write_header()
                        .unwrap()
                        .write_image_data(shot.as_bytes())
                        .unwrap();
                }
            }
        }

        // Exercise the real Slint timers and input at a small rendering size.
        window.set_size(slint::PhysicalSize::new(390, 360));
        let advance = |ms| {
            clock.set(clock.get() + ms);
            slint::platform::update_timers_and_animations();

            slint::platform::update_timers_and_animations();
        };
        view.set_phase(4);
        advance(1);
        view.set_phase(7);
        advance(1);
        advance(2900);
        assert!(view.get_visible_controls());
        advance(110);
        assert!(!view.get_visible_controls());
        use slint::platform::{PointerEventButton, WindowEvent};
        let button = PointerEventButton::Left;
        let position = slint::LogicalPosition::new(195., 284.);
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        assert!(view.get_visible_controls());
        set_world(&view, 1022);
        advance(1);
        assert_eq!(view.get_visual(), 5);
        let mut pixels = vec![slint::Rgb8Pixel::default(); 390 * 360];
        let mut draw = || {
            window.draw_if_needed(|renderer| {
                renderer.render(&mut pixels, 390);
            })
        };
        let mut changes = 0;
        for _ in 0..14 {
            advance(66);
            changes += usize::from(draw());
        }
        assert!((2..=12).contains(&changes), "fade frame count: {changes}");
        advance(4000);
        draw();
        set_world(&view, 1022);
        advance(1000);
        assert!(!draw(), "unchanged weather should not repaint");
        view.set_phase(4);
        advance(1);
        advance(4000);
        assert!(view.get_visible_controls());
        assert!(slint::platform::duration_until_next_timer_update().is_none());
    }
}
