use crate::host::Host;
use igmp_player::{
    output::{OpenDevice, RATE, Reader, Stream},
    store::Bundle,
    transport::{Phase, Snapshot},
};
use slint::Model;
use std::{
    io::{self, Read},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[test]
fn stereo_sample_limits() {
    assert_eq!(
        [-2., -1., -0.25, 0., 0.25, 1., 2.].map(crate::pcm16),
        [i16::MIN, i16::MIN, -8192, 0, 8192, i16::MAX, i16::MAX]
    );
}

#[derive(Debug)]
struct Files(PathBuf);
impl Bundle for Files {
    fn open(&self, key: &str) -> io::Result<Box<dyn Read>> {
        Ok(Box::new(std::fs::File::open(self.0.join(key))?))
    }
}

#[derive(Default)]
struct Endpoint {
    reader: Option<Reader>,
    paused: bool,
}
#[derive(Clone, Default)]
struct Speaker(Arc<Mutex<Endpoint>>);
impl Stream for Speaker {
    fn pause(&self) -> igmp_player::Result<()> {
        self.0.lock().unwrap().paused = true;
        Ok(())
    }
    fn resume(&self) -> igmp_player::Result<()> {
        self.0.lock().unwrap().paused = false;
        Ok(())
    }
}
impl Speaker {
    fn open(&self) -> OpenDevice {
        let handle = self.clone();
        Box::new(move |reader| {
            *handle.0.lock().unwrap() = Endpoint {
                reader: Some(reader),
                paused: false,
            };
            Ok(Box::new(handle.clone()))
        })
    }
    fn pull(&self, frames: usize) -> Vec<i16> {
        let mut data = vec![0; frames * 2];
        let mut endpoint = self.0.lock().unwrap();
        if !endpoint.paused
            && let Some(reader) = endpoint.reader.as_mut()
        {
            reader.fill(&mut data, RATE, 2, crate::pcm16);
        }
        data
    }
}

#[track_caller]
fn until(h: &mut Host, audio: &Speaker, done: impl Fn(&Snapshot) -> bool) {
    let start = Instant::now();
    loop {
        let _ = h.take_events();
        if let Some(s) = h.ui.snapshot() {
            assert!(s.problem.is_none(), "playback error {:?}", s.problem);
            if done(&s) {
                let _ = h.take_events();
                return;
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "state not reached {:?}",
            h.ui.snapshot().map(|s| (
                s.phase,
                s.current.map(|p| (p.id, p.artwork)),
                s.consent.is_some()
            ))
        );
        audio.pull(240);
        thread::sleep(Duration::from_millis(5));
    }
}

fn screen(h: &mut Host, name: &str, w: u32, height: u32) {
    let mut pixels = vec![0; w as usize * height as usize * 4];
    assert_eq!(h.surface.render(w, height, 1., &mut pixels, true), 1);
    let (rgba, tail) = pixels.as_chunks::<4>();
    assert!(tail.is_empty() && rgba.iter().all(|p| p[3] == 255));
    assert!(rgba.iter().filter(|p| p[0] > 175).count() > 300);
    if let Some(dir) = std::env::var_os("IGMP_TEST_SNAPSHOTS") {
        let path = PathBuf::from(dir);
        std::fs::create_dir_all(&path).unwrap();
        let file = std::fs::File::create(path.join(format!("{name}-{w}.png"))).unwrap();
        let mut encoder = png::Encoder::new(file, w, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
    }
}

fn scroll_settings(h: &mut Host) {
    assert!(h.surface.insets(35., 0., 0., 12.));
    assert!(!h.surface.insets(0., f32::NAN, 0., 0.));
    assert_eq!(h.surface.view.get_left_safe(), 35.);
    h.surface.view.set_panel(2);
    screen(h, "settings", 800, 360);
    assert_eq!(h.surface.view.get_settings_offset(), 0.);
    // Dispatch exactly the pointer sequence used by the HarmonyOS bridge.
    // Start on an actionable row. Scrolling must not select that row.
    h.surface.touch(0, 400., 240.);
    for y in [225., 195., 165., 135., 105., 80.] {
        h.surface.touch(1, 400., y);
        h.surface.drain();
    }
    h.surface.touch(2, 400., 80.);
    screen(h, "scrolled", 800, 360);
    assert_eq!(h.surface.view.get_panel(), 2);
    assert!(h.surface.view.get_settings_offset() < -60.);
    assert!(h.surface.insets(0., 35., 0., 12.));
    screen(h, "portrait-settings", 390, 844);
    assert_eq!(h.surface.view.get_left_safe(), 0.);
    assert_eq!(h.surface.view.get_top_safe(), 35.);
    assert!(h.dispatch(8));
    assert!(h.surface.insets(0., 0., 0., 0.));
}

// Uses the same packaged catalog and player code, with a simulated, muted
// hardware sink. It cannot establish native system audio or battery behavior.
#[test]
#[ignore = "needs the two-pack HAP library and its public pin"]
fn bundled_playback_and_controls() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::env::var_os("IGMP_TEST_HAP_LIBRARY").expect("set IGMP_TEST_HAP_LIBRARY");
    let pin = std::env::var("IGMP_TEST_HAP_PIN").expect("set IGMP_TEST_HAP_PIN");
    let lib = Arc::new(Files(root.into()));
    let store = igmp_client::source::bundled(dir.path(), lib, &pin, true).unwrap();
    let audio = Speaker::default();
    let mut h = Host::open(store, audio.open(), true).unwrap();
    until(&mut h, &audio, |s| s.items.len() == 2 && !s.refreshing);
    let items = h.ui.snapshot().unwrap().items;
    assert_eq!(
        [&items[0].id, &items[1].id].map(String::as_str),
        ["minecraft-java", "tft-set10"]
    );
    let tap = |h: &Host, y| {
        assert!(h.surface.touch(0, 333., y));
        assert!(h.surface.touch(2, 333., y));
    };
    let rows = h.surface.view.get_packs();
    assert_eq!(rows.row_count(), 2);
    assert!(h.surface.view.get_offline());
    assert!(rows.row_data(0).unwrap().status.contains("离线"));
    assert!(rows.row_data(1).unwrap().status.contains("合成示例"));
    for (w, ht) in [(320, 568), (740, 360), (900, 1200), (1366, 768), (390, 844)] {
        screen(&mut h, "library", w, ht);
    }
    assert_eq!(h.surface.render(10, 10, 1., &mut [0; 10], true), -1);
    assert!(!h.surface.touch(18, 0., 0.));
    tap(&h, 286.);
    until(&mut h, &audio, |s| s.consent.is_some());
    assert!(h.ui.snapshot().unwrap().current.is_none());
    assert!(h.dispatch(8));
    until(&mut h, &audio, |s| s.consent.is_none());
    screen(&mut h, "after-decline", 390, 844);
    tap(&h, 371.);
    until(&mut h, &audio, |s| {
        s.playing()
            && s.current
                .as_ref()
                .is_some_and(|p| p.id == "tft-set10" && p.artwork.is_some())
    });
    screen(&mut h, "playing", 390, 844);
    let mut peak = 0;
    for i in 0..120 {
        let frames = [192, 480, 960, 288][i % 4];
        let block = audio.pull(frames);
        peak = peak.max(block.iter().map(|x| x.unsigned_abs()).max().unwrap());
        thread::sleep(Duration::from_secs_f64(frames as f64 / RATE as f64));
    }
    assert!(peak > 100);
    assert!(h.dispatch(6));
    assert!(h.dispatch(2));
    until(&mut h, &audio, |s| s.phase == Phase::Paused);
    assert!(audio.pull(480).iter().all(|&v| v == 0));
    assert!(h.dispatch(1));
    until(&mut h, &audio, |s| s.playing());
    assert!(audio.pull(960).iter().any(|&v| v != 0));
    assert!(h.dispatch(7));
    assert!(h.dispatch(5));
    until(&mut h, &audio, |s| s.phase == Phase::Paused);
    scroll_settings(&mut h);
    for _ in 0..5 {
        h.dispatch(1);
        h.dispatch(2);
    }
    h.dispatch(1);
    until(&mut h, &audio, |s| s.playing());
    screen(&mut h, "landscape", 740, 360);
    assert!(h.surface.delay() >= -1);
    h.surface.view.invoke_action(8, false);
    let events: Vec<serde_json::Value> = serde_json::from_str(&h.take_events()).unwrap();
    let event = events.iter().find(|e| e["kind"] == "import").unwrap();
    let folder = PathBuf::from(event["value"].as_str().unwrap());
    assert!(folder.starts_with(dir.path()) && folder.ends_with("imports/tft-set10"));
    assert!(!h.take_events().contains("imports"));
    h.dispatch(3);
    h.dispatch(4);
    until(&mut h, &audio, |s| {
        s.phase == Phase::Idle && s.current.is_none()
    });
    h.surface.view.invoke_action(7, false);
    until(&mut h, &audio, |s| !s.zh);
    let rows = h.surface.view.get_packs();
    assert!(rows.row_data(0).unwrap().status.contains("Offline"));
    let stems = rows.row_data(1).unwrap().status;
    assert!(stems.contains("Synth demo") && stems.contains("Installed"));
    screen(&mut h, "english", 390, 844);
    // Distinguishable left and right samples must actually replace the demo.
    // These fixtures are created only in the temporary user import directory.
    for (side, sample) in [("l", 8000i16), ("r", -8000i16)] {
        std::fs::write(
            folder.join(format!("opening-{side}.pcm")),
            sample.to_le_bytes().repeat(48_000),
        )
        .unwrap();
    }
    h.surface.view.invoke_choose(1, 0);
    until(&mut h, &audio, |s| s.playing());
    let mut stereo = 0;
    for _ in 0..30 {
        let data = audio.pull(480);
        stereo += data
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|p| p[0] > 50 && p[1] < -50)
            .count();
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        stereo > 5_000,
        "expected imported stereo opening, got {stereo} matching frames"
    );
    h.dispatch(4);
    until(&mut h, &audio, |s| s.phase == Phase::Idle);
    // Leave the old pair in place. The 44.1 kHz WAV has the opposite
    // polarity, so counting frames checks priority and channel mapping.
    let bytes = 2 * 44_100 * 6u32;
    let mut wave = b"RIFF".to_vec();
    wave.extend((bytes + 36).to_le_bytes());
    wave.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    wave.extend(44_100u32.to_le_bytes());
    wave.extend((44_100 * 6u32).to_le_bytes());
    wave.extend(b"\x06\0\x18\0data");
    wave.extend(bytes.to_le_bytes());
    wave.extend([0, 0, 0xe0, 0, 0, 0x20].repeat(88_200));
    std::fs::write(folder.join("opening.wav"), wave).unwrap();
    h.surface.view.invoke_choose(1, 0);
    until(&mut h, &audio, |s| s.playing());
    let mut native = 0;
    let mut legacy = 0;
    for _ in 0..30 {
        for [l, r] in audio.pull(480).as_chunks::<2>().0 {
            native += usize::from(*l < -50 && *r > 50);
            legacy += usize::from(*l > 50 && *r < -50);
        }
        thread::sleep(Duration::from_millis(10));
    }
    if items[1].revision == 9 {
        // Upgrading the player alone must preserve the previous PCM-only pack.
        assert!(legacy > 5_000 && native == 0, "r9 PCM frames: {legacy}");
    } else {
        assert!(native > 5_000, "imported WAV frames: {native}");
    }
    h.dispatch(4);
    until(&mut h, &audio, |s| s.phase == Phase::Idle);
    assert!(!h.dispatch(999));
    println!(
        "catalog, refusal, S16 peak {peak}, pause/resume, interrupt, rotate, stop, language, {stereo} paired PCM and {native} stereo WAV frames OK"
    );
}
