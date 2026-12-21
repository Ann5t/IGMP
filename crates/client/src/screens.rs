//! Headless software-renderer checks against the actual shared Slint component.
use super::binding::apply;
use super::view::Player;
use igmp_player::{
    catalog::{Glyph, Notice, OptionSpec, OptionValue},
    transport::{Consent, Entry, Phase, Playing, Problem, Progress, Snapshot},
};
use igmp_protocol::{Display, Settings, Text};
use slint::{
    ComponentHandle, Model,
    platform::{
        Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::MinimalSoftwareWindow,
    },
};
use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

struct Headless(Rc<MinimalSoftwareWindow>, Rc<Cell<u64>>);
impl Platform for Headless {
    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(self.1.get())
    }
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}
fn capture(
    w: &MinimalSoftwareWindow,
    name: &str,
    width: u32,
    height: u32,
) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    slint::platform::update_timers_and_animations();
    let shot = w.take_snapshot().unwrap();
    assert_eq!((shot.width(), shot.height()), (width, height));
    if let Some(path) = std::env::var_os("IGMP_TEST_SNAPSHOTS") {
        let dir = PathBuf::from(path);
        std::fs::create_dir_all(&dir).unwrap();
        let file = std::fs::File::create(dir.join(format!("{width}-{name}.png"))).unwrap();
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(shot.as_bytes())
            .unwrap();
    }
    shot
}

// Exercise the packaged releases without requiring local audio or a catalog.
fn library_source_notes(v: &Player, preview: Option<&Snapshot>) {
    let entry = |id: &str, manifest: &str| Entry {
        id: id.into(),
        title: Text::new(id, id),
        revision: 12,
        play_manifest: Some(manifest.into()),
        bytes: 1_500_000,
        installed: false,
        included: true,
        update: false,
        supported: true,
        rollback: false,
    };
    let mut s = preview.cloned().unwrap_or_else(|| Snapshot {
        local_library: true,
        items: vec![
            entry(
                "minecraft-java",
                "b2909064e56cb0b2ec2989e9def151771ce7b4a35ef1f7c12abb5ad50adb376b",
            ),
            entry(
                "tft-set10",
                "7a6ccdb2ac6eed664467da15a1b34ddf2f191910a7060d19472794cc9943b269",
            ),
        ],
        ..Snapshot::default()
    });
    s.zh = false;
    s.local_library = true;
    let status = |i| v.get_packs().row_data(i).unwrap().status;
    apply(v, None, &s);
    assert!(status(0).contains("400 MiB") && status(0).contains("after consent"));
    assert!(status(0).contains("Default world") && status(0).contains("Official audio"));
    assert!(status(1).contains("Synth demo") && status(1).contains("missing"));
    let old = s.clone();
    s.zh = true;
    apply(v, Some(&old), &s);
    assert!(status(0).contains("默认世界约 400 MiB") && status(0).contains("确认后下载官方音频"));
    assert!(status(1).contains("分轨") && status(1).contains("合成示例"));
    let old = s.clone();
    s.offline = true;
    apply(v, Some(&old), &s);
    assert!(v.get_offline() && status(0).contains("离线") && !status(0).contains("下载"));
    assert!(status(1).contains("合成示例"));

    // An update can have a different revision from the file Play will use.
    s.zh = false;
    s.offline = false;
    s.items[0].installed = true;
    s.items[1].revision += 1;
    s.items[1].update = true;
    apply(v, None, &s);
    assert!(status(0).contains("Installed") && status(0).contains("400 MiB"));
    assert!(status(1).contains("Update available") && status(1).contains("Synth demo"));
    let old = s.clone();
    s.items[0].supported = false;
    s.items[1].update = false;
    s.items[1].revision -= 1;
    s.items[1].play_manifest = Some("0".repeat(64));
    apply(v, Some(&old), &s);
    assert!(!v.get_packs().row_data(0).unwrap().ready && status(0).contains("Update IGMP"));
    assert!(!status(1).contains("Synth demo"));
    let old = s.clone();
    s.items[0].supported = true;
    s.items[0].id = "other".into();
    s.items[1].play_manifest = None;
    apply(v, Some(&old), &s);
    assert_eq!(status(0), "Installed");
    assert!(!status(1).contains("Synth demo"));
}

#[test]
fn four_layouts_use_the_same_touch_targets() {
    let window = MinimalSoftwareWindow::new(Default::default());
    let clock = Rc::new(Cell::new(0));
    slint::platform::set_platform(Box::new(Headless(window.clone(), clock.clone()))).unwrap();
    let v = Player::new().unwrap();
    v.show().unwrap();
    library_source_notes(&v, None);
    let click = |x, y| {
        let position = slint::LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        slint::platform::update_timers_and_animations();
    };
    let confirmations = Rc::new(Cell::new(0));
    let clicked = confirmations.clone();
    v.on_confirm(move || clicked.set(clicked.get() + 1));
    let mut base = Snapshot {
        zh: true,
        volume: 70,
        effects: 100,
        keep_open: true,
        ..Snapshot::default()
    };
    // Optional real paired catalog; otherwise run using game-independent fixtures.
    let mut art = [None, None];
    let release = std::env::var_os("IGMP_TEST_RELEASE_CATALOG");
    if let Some(root) = release
        .clone()
        .or_else(|| std::env::var_os("IGMP_TEST_CATALOG"))
    {
        let dir = PathBuf::from(root);
        let store =
            crate::source::configure(&dir.join("test-ui"), Some(&dir), true, vec![]).unwrap();
        let token = igmp_player::store::Cancel::default();
        let index = store.refresh(&token).unwrap();
        for (i, r) in index.catalog().items().into_iter().take(2).enumerate() {
            base.items.push(Entry {
                id: r.id.clone(),
                play_manifest: Some(r.manifest.sha256.clone()),
                title: r.title.clone(),
                revision: r.revision,
                bytes: r.download_bytes,
                installed: false,
                included: true,
                update: false,
                supported: true,
                rollback: false,
            });
            let offer = store
                .offer(
                    &index,
                    &Default::default(),
                    &r.id,
                    igmp_player::library::Target::Play,
                )
                .unwrap();
            let p = offer.prepare(r.terms().as_deref(), &token).unwrap();
            let art_keys = &p.manifest().artwork;
            for (name, pair) in art_keys {
                for (tall, file) in [(false, &pair.wide), (true, &pair.tall)] {
                    let path = p.artwork(name, tall, true, &token).unwrap();
                    let decoded =
                        slint::Image::load_from_path(&path).expect("Slint artwork decoder");
                    let size = decoded.size();
                    assert!(size.width > 0 && size.height > 0, "{}", file.sha256);
                }
            }
            let key = art_keys
                .get_key_value("lake")
                .map_or_else(|| art_keys.keys().next().unwrap(), |(k, _)| k);
            let pair = [
                p.artwork(key, false, true, &token).unwrap(),
                p.artwork(key, true, true, &token).unwrap(),
            ];
            art[i] = Some((
                pair,
                p.manifest().artwork[key].glyph,
                p.manifest().settings.clone(),
                r.notice.clone(),
                p.manifest().attribution.clone(),
            ));
        }
        // An unreviewed local build may reuse the same id and revision. For
        // distribution, check the actual manifest digests in both languages.
        if release.is_some() {
            library_source_notes(&v, Some(&base));
        }
    } else {
        for (i, name) in ["River valley", "Night session"].iter().enumerate() {
            base.items.push(Entry {
                id: format!("fixture-{i}"),
                play_manifest: None,
                title: Text::new(*name, "本地试听声景"),
                revision: 1,
                bytes: 1_500_000,
                installed: false,
                included: true,
                update: false,
                supported: true,
                rollback: false,
            });
        }
    }
    let (title, notice) = (
        &base.items[0].title,
        art[0].as_ref().and_then(|a| a.3.clone()).unwrap_or(Notice {
            version: 1,
            text: Text::new(
                "Use only files you are allowed to play.",
                "请确认你可以使用这些音频。",
            ),
            links: vec![],
        }),
    );
    let mut terms = base.clone();
    terms.consent = Some(Consent {
        ticket: 1,
        title: title.clone(),
        notice,
    });
    for (width, height) in [(1366, 768), (740, 360), (900, 1200), (390, 844), (300, 240)] {
        window.set_size(slint::PhysicalSize::new(width, height));
        let small = width.min(height) < 600;
        v.set_mobile(small);
        v.set_top_safe(if small { 36. } else { 0. });
        // An off-centre landscape cutout and a side navigation bar.
        let (left, right) = if width == 740 { (56., 16.) } else { (0., 0.) };
        v.set_left_safe(left);
        v.set_right_safe(right);
        let middle = (width as f32 + left - right) / 2.;
        v.set_bottom_safe(if small { 42. } else { 0. });
        v.set_panel(1);
        base.local_library = true;
        let mut english = base.clone();
        english.zh = false;
        apply(&v, None, &english);
        assert_eq!(
            v.get_packs().row_data(1).unwrap().name,
            base.items[1].title.en
        );
        capture(&window, "library-en", width, height);
        apply(&v, Some(&english), &base);
        assert_eq!(
            v.get_packs().row_data(1).unwrap().name,
            base.items[1].title.zh
        );
        capture(&window, "library", width, height);
        let mut offline = base.clone();
        offline.offline = true;
        apply(&v, Some(&base), &offline);
        capture(&window, "library-offline", width, height);
        offline.zh = false;
        apply(&v, None, &offline);
        capture(&window, "library-offline-en", width, height);
        apply(&v, Some(&offline), &base);
        let mut saved = base.clone();
        saved.local_library = false;
        saved.cached = true;
        saved.library_problem = Some(Problem::Network);
        saved.items[0].update = true;
        apply(&v, Some(&base), &saved);
        assert!(v.get_problem().is_empty() && !v.get_library_problem().is_empty());
        assert!(v.get_packs().row_data(0).unwrap().upgrade);
        capture(&window, "saved", width, height);
        apply(&v, Some(&saved), &base);
        assert!(v.get_library_problem().is_empty());
        apply(&v, Some(&base), &terms);
        capture(&window, "terms", width, height);
        let count = confirmations.get();
        let confirm_y = height as f32 - 32. - if small { 42. } else { 0. };
        let center = if width >= 920 && height >= 450 {
            width as f32 * 0.94 - 257.
        } else {
            middle
        };
        click(center + 48., confirm_y);
        assert_eq!(confirmations.get(), count + 1, "consent visible at {width}");
        // A saved revision can be newer than the active one after a rollback.
        // Both operations stay reachable, including on a short landscape phone.
        let chosen = Rc::new(Cell::new(None));
        let selected = chosen.clone();
        v.on_choose(move |row, operation| selected.set(Some((row, operation))));
        let mut available = base.clone();
        available.items[0].installed = true;
        available.items[0].update = true;
        available.items[0].rollback = true;
        for (kind, caption) in [(1, "update"), (2, "restore")] {
            available.zh = kind == 2;
            apply(&v, None, &available);
            v.set_confirm_name(title.get(available.zh).into());
            v.set_confirm_row(0);
            v.set_confirm_kind(kind);
            capture(&window, caption, width, height);
            click(center + 48., confirm_y);
            assert_eq!(chosen.take(), Some((0, kind)), "{caption} at {width}");
            assert_eq!(v.get_confirm_kind(), 0);
        }
        v.set_confirm_kind(2);
        let mut refreshed = available.clone();
        refreshed.catalog_sequence += 1;
        refreshed.items.swap(0, 1);
        apply(&v, Some(&available), &refreshed);
        assert_eq!(v.get_confirm_kind(), 0);
        assert_eq!(chosen.get(), None);
        for (i, a) in art.iter().enumerate() {
            let entry = &base.items[i];
            let options = a.as_ref().map(|a| a.2.clone()).unwrap_or_else(|| {
                vec![OptionSpec {
                    key: "test".into(),
                    label: Text::new("Light", "光照"),
                    values: vec![OptionValue {
                        value: "auto".into(),
                        label: Text::new("Auto", "自动"),
                    }],
                }]
            });
            let current = Playing {
                show_detail: i == 1,
                artist: Text::new("C418", "C418"),
                id: entry.id.clone(),
                title: entry.title.clone(),
                attribution: a.as_ref().and_then(|a| a.4.clone()),
                revision: 1,
                next: Text::new("Next", "下一项"),
                options,
                settings: Settings::new(),
                imports: Some("example".into()),
                display: Display {
                    title: if i == 0 {
                        Text::new("Mice On Venus", "Mice On Venus")
                    } else {
                        Text::new("Disco / Heartsteel / Jazz", "迪斯科 / 心之钢 / 爵士乐")
                    },
                    detail: if i == 0 {
                        Text::new("Evening", "平原 · 日落 · 晴")
                    } else {
                        Text::new(
                            "S10 3-4 · Carousel 2/4 · Up next",
                            "S10 3-4 · 选秀 2/4 · 即将轮到你",
                        )
                    },
                    background: "scene".into(),
                },
                artwork: a.as_ref().map(|a| a.0[usize::from(height > width)].clone()),
                glyph: a.as_ref().map_or(Glyph::Wave, |a| a.1),
            };
            let mut s = base.clone();
            s.current = Some(current);
            s.phase = Phase::Playing;
            s.progress = Progress {
                done: 43,
                total: 80,
                missing: 0,
                retrying: false,
            };
            apply(&v, None, &s);
            if let Some(note) = a.as_ref().and_then(|a| a.4.as_ref()) {
                assert_eq!(v.get_attribution(), note.get(s.zh));
            }
            if a.is_some() {
                assert!(v.get_still().size().width > 0);
            }
            v.set_controls(true);
            slint::platform::update_timers_and_animations();
            clock.set(clock.get() + 225);
            capture(&window, &format!("home-{i}"), width, height);
            // Exercise both languages with the controls and the second line visible.
            // Keep the original single-line case for earlier soundscapes.
            let mut status = s.clone();
            let sound = status.current.as_mut().unwrap();
            sound.show_detail = true;
            if i == 0 {
                sound.display.detail = Text::new(
                    "Plains · Dusk · Clear · Heading home",
                    "平原 · 日落 · 晴 · 回营地",
                );
            }
            for (zh, lang) in [(true, "zh"), (false, "en")] {
                status.zh = zh;
                apply(&v, None, &status);
                assert_eq!(
                    v.get_status_line(),
                    status.current.as_ref().unwrap().display.detail.get(zh)
                );
                let rendered = capture(&window, &format!("status-{i}-{lang}"), width, height);
                // A space keeps the second line and its layout, but draws no glyphs.
                let detail = v.get_status_line();
                v.set_status_line(" ".into());
                let blank = window.take_snapshot().unwrap();
                v.set_status_line(detail);
                assert!(
                    rendered.as_bytes() != blank.as_bytes(),
                    "invisible status for {i}-{lang} at {width}x{height}"
                );
            }
            apply(&v, Some(&status), &s);
            let key = if small { 48.0 } else { 60.0 };
            let edge = if small { 42.0 } else { 0.0 }
                + if height < 400 {
                    10.0
                } else if height > width {
                    (height as f32 * 0.07).min(64.0)
                } else {
                    24.0
                };
            let y = height as f32 - edge - key / 2.0 - 6.;
            click(middle + key + 18., y);
            assert_eq!(v.get_panel(), 2, "settings button at {width}");
            capture(&window, &format!("settings-{i}"), width, height);
            if i == 0 {
                let mut offline = s.clone();
                offline.progress = Progress {
                    done: 169,
                    total: 169,
                    missing: 25,
                    retrying: true,
                };
                apply(&v, Some(&s), &offline);
                assert!(v.get_incomplete());
                assert_eq!(v.get_progress(), "自动重试中 · 尚缺 25 个文件");
                capture(&window, "retrying", width, height);
                let mut complete = offline.clone();
                complete.progress.retrying = false;
                complete.progress.missing = 0;
                apply(&v, Some(&offline), &complete);
                assert!(!v.get_incomplete());
                assert_eq!(v.get_progress(), "可离线播放");
                assert_eq!(v.get_panel(), 2);
                apply(&v, Some(&complete), &s);
            }
            if i == 1 {
                v.set_panel(4);
                capture(&window, "about", width, height);
                assert!(v.invoke_back());
                assert_eq!(v.get_panel(), 2, "return to settings at {width}");
            }
            assert!(v.invoke_back());
            click(middle - key - 18., y);
            assert_eq!(v.get_panel(), 3, "volume button at {width}");
            if i == 0 {
                capture(&window, "levels", width, height);
            }
            assert!(v.invoke_back());
            slint::platform::update_timers_and_animations();
            clock.set(clock.get() + 3150);
            slint::platform::update_timers_and_animations();
            assert!(!v.get_controls(), "the player should settle at {width}");
            clock.set(clock.get() + 210);
            capture(&window, &format!("idle-{i}"), width, height);
            if i == 1 {
                assert_eq!(v.get_status_line(), "S10 3-4 · 选秀 2/4 · 即将轮到你");
                let mut result = s.clone();
                result.current.as_mut().unwrap().display.detail =
                    Text::new("S10 6-2 · Victory · #1", "S10 6-2 · 第 1 名 · 胜利");
                apply(&v, Some(&s), &result);
                assert!(!v.get_controls());
                capture(&window, "finale", width, height);
                let mut english = s.clone();
                english.zh = false;
                apply(&v, Some(&result), &english);
                assert_eq!(v.get_status_line(), "S10 3-4 · Carousel 2/4 · Up next");
                capture(&window, "stage-en", width, height);
                let mut gap = s.clone();
                gap.phase = Phase::Gap;
                apply(&v, Some(&english), &gap);
                assert!(v.get_status_line().is_empty());
                apply(&v, Some(&gap), &s);
            } else {
                assert!(v.get_status_line().is_empty());
            }
            // A tap where the settings button used to be must only wake the player.
            click(middle + key + 18., y);
            assert_eq!(v.get_panel(), 0);
            assert!(v.get_controls());
            if i == 0 {
                v.set_panel(2);
                v.set_panel(8);
                capture(&window, "timer", width, height);
                assert!(v.invoke_back());
                assert_eq!(v.get_panel(), 2);
                if let Some(row) = s
                    .current
                    .as_ref()
                    .unwrap()
                    .options
                    .iter()
                    .position(|o| o.values.len() > 2)
                {
                    v.invoke_open_option(row as i32);
                    assert_eq!(v.get_panel(), 9);
                    capture(&window, "choice", width, height);
                    assert!(v.invoke_back());
                    assert_eq!(v.get_panel(), 2);
                }
                if small {
                    v.set_panel(10);
                    capture(&window, "awake", width, height);
                    v.invoke_start_dim(false);
                    let black = window.take_snapshot().unwrap();
                    assert!(
                        black
                            .as_bytes()
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .all(|p| p[..3] == [0; 3])
                    );
                    assert!(v.invoke_back() && !v.get_dim());
                    v.invoke_start_dim(true);
                    capture(&window, "dim", width, height);
                    clock.set(clock.get() + 60_100);
                    slint::platform::update_timers_and_animations();
                    assert_eq!(v.get_drift(), 1);
                    click(22., 45.);
                    assert!(!v.get_dim());
                    v.invoke_start_dim(true);
                    let mut paused = s.clone();
                    paused.phase = Phase::Paused;
                    apply(&v, Some(&s), &paused);
                    assert!(!v.get_dim());
                    apply(&v, Some(&paused), &s);
                }
            }
        }
    }
}
