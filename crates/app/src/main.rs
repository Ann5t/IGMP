#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use igmp_core::{Phase, Session, journal::Journal, phrase};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    time::Duration,
};
mod nature;
mod profile;
#[cfg(all(windows, feature = "ui"))]
mod tray;
#[cfg(feature = "ui")]
mod ui;
#[derive(Clone, Copy, Debug)]
enum Cmd {
    Play(u64),
    Pause,
    Next,
    Rules(u8),
    Ambient(bool),
    Music(u8),
    Game(bool),
    Prepare,
    Exit,
}
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
use igmp_core::music::{Library, Rules, Track};
enum Output {
    Tone(cpal::Stream),
    File(rodio::Player, Arc<rodio::MixerDeviceSink>),
}
struct Voice {
    stream: Output,
    flag: Arc<AtomicU8>,
}
impl Voice {
    fn status(&self) -> u8 {
        match &self.stream {
            Output::Tone(_) => self.flag.load(Ordering::Relaxed),
            Output::File(player, _sink) => {
                if player.empty() {
                    2
                } else {
                    u8::from(self.flag.load(Ordering::Relaxed) != 0)
                }
            }
        }
    }
    fn pause(&self) -> Result<()> {
        match &self.stream {
            Output::Tone(s) => s.pause()?,
            Output::File(p, _) => p.pause(),
        }
        Ok(())
    }
    fn resume(&self) -> Result<()> {
        match &self.stream {
            Output::Tone(s) => s.play()?,
            Output::File(p, _) => p.play(),
        }
        Ok(())
    }
}
// One relaxed atomic update per second of samples consumed. No logging,
// allocation or clock reads on the mixer thread.
fn with_progress(
    src: impl rodio::Source + Send + 'static,
    flag: Arc<AtomicU8>,
) -> impl rodio::Source + Send {
    let mut beat = 0u8;
    src.periodic_access(Duration::from_secs(1), move |_| {
        beat = beat.saturating_add(1);
        flag.store(beat, Ordering::Relaxed);
        if beat == 255 {
            beat = 0;
        }
    })
}
fn local(t: Track, level: f32, sink: Arc<rodio::MixerDeviceSink>) -> Result<Voice> {
    use rodio::Source;
    let decoder = rodio::Decoder::try_from(std::fs::File::open(t.file)?)?;
    let player = rodio::Player::connect_new(sink.mixer());
    player.set_volume(t.gain * level);
    let flag = Arc::new(AtomicU8::new(0));
    player.append(with_progress(
        decoder.fade_in(Duration::from_millis(320)),
        flag.clone(),
    ));
    Ok(Voice {
        stream: Output::File(player, sink),
        flag,
    })
}
fn start(track: u8, j: &mut Journal) -> Result<Voice> {
    let dev = cpal::default_host()
        .default_output_device()
        .ok_or("no device")?;
    let cfg = dev.default_output_config()?;
    let rate = cfg.sample_rate();
    let channels = cfg.channels() as usize;
    j.write("sample_rate", rate as i64)?;
    let pcm = phrase(track, rate);
    let mut pos = 0;
    let flag = Arc::new(AtomicU8::new(0));
    let out = flag.clone();
    let error = flag.clone();
    let s = dev.build_output_stream(
        cfg.into(),
        move |buf: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let _ = out.compare_exchange(0, 1, Ordering::Relaxed, Ordering::Relaxed);
            for f in buf.chunks_exact_mut(channels) {
                f.fill(pcm.get(pos).copied().unwrap_or(0.));
                pos += 1;
            }
            if pos > pcm.len() + rate as usize / 12 {
                let _ = out.compare_exchange(1, 2, Ordering::Relaxed, Ordering::Relaxed);
            }
        },
        move |_| error.store(3, Ordering::Relaxed),
        None,
    )?;
    s.play()?;
    Ok(Voice {
        stream: Output::Tone(s),
        flag,
    })
}
fn run(
    rx: Receiver<Cmd>,
    notify: &dyn Fn(i32),
    title: &dyn Fn(&std::path::Path),
    gap: u64,
    lab: bool,
) -> Result<()> {
    let root = profile::root()?.join("diagnostics");
    let mut j = Journal::open(&root)?;
    j.write("configured_gap_ms", gap as i64)?;
    let mut state = Session::new(gap);
    let mut music = if profile::lab() {
        1.
    } else {
        f32::from(
            profile::read("music-percent")
                .filter(|v| matches!(v, 25 | 50 | 75 | 100))
                .unwrap_or(100),
        ) / 100.
    };
    let mut base_gain = 1.0;
    let mut voice: Option<Voice> = None;
    let continuous = !lab && !std::env::args().any(|a| a == "--ui-lab");
    let mut library = Library::new(
        root.with_file_name("music"),
        std::env::var_os("APPDATA")
            .map(|dir| std::path::PathBuf::from(dir).join(".minecraft/assets/objects")),
    );
    if let Some(dir) = std::env::var_os("APPDATA") {
        library.add_objects(std::path::PathBuf::from(dir).join("PrismLauncher/assets/objects"));
    }
    if let Some(dir) = std::env::var_os("IGMP_ASSETS") {
        library.add_objects(std::path::PathBuf::from(dir).join("objects"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for relative in [
            ".minecraft/assets/objects",
            "PrismLauncher/assets/objects",
            "assets/objects",
        ] {
            library.add_objects(dir.join(relative));
        }
    }
    let mut rules = Rules(if profile::lab() {
        108
    } else {
        profile::rules()
    });
    let mut world = igmp_core::world::World::open(root.with_file_name("world-v1.json"));
    let mut nature = nature::Nature::default();
    library.add_objects(root.with_file_name("listen-26.4").join("assets/objects"));
    let external = library.enable_cache();
    let assets_root = root.parent().unwrap().to_path_buf();
    let mut remix = None;
    let saved = continuous && !profile::lab() && profile::read("game") == Some(1);
    if saved {
        match igmp_core::remix::Player::open(&assets_root.join("s10"), fastrand::u64(..)) {
            Ok(p) => {
                remix = Some(p);
                notify(801);
            }
            Err(_) => {
                notify(802);
                j.write("s10_pack_error", 1)?;
            }
        }
    }
    let mut shown = String::new();
    let mut download = continuous && !saved && profile::online();
    if download {
        igmp_core::assets::prepare(
            assets_root.clone(),
            external.clone(),
            rules,
            world.scene(rules),
        );
    }
    let mut planner = igmp_core::ambient::Planner::default();
    let mut ambient_at = 0;
    let mut enabled = profile::lab() || profile::read("nature") != Some(0);
    let mut current = rules;
    let mut first = false;
    let mut deadline = None;
    let mut last = -1;
    let mut timeout_ms = 0;
    let mut progress = 0;
    let mut interrupted = false;
    loop {
        let now = j.ms();
        state.tick(now);
        if let Phase::Playing(track) = state.phase
            && voice.is_none()
            && !state.paused
        {
            if let Some(d) = deadline {
                j.write("wake_late_ms", now.saturating_sub(d) as i64)?;
            }
            j.write("request", track as i64)?;
            let source = if continuous && remix.is_none() {
                current = rules;
                ambient_at = 0;
                notify(world.update(now, true, current, &mut j));
                library.pick(rules, world.scene(rules))
            } else {
                None
            };
            let result = if remix.is_some() {
                base_gain = 1.;
                nature.device().map(|sink| {
                    let player = rodio::Player::connect_new(sink.mixer());
                    player.set_volume(music);
                    Voice {
                        stream: Output::File(player, sink),
                        flag: Arc::new(AtomicU8::new(0)),
                    }
                })
            } else if let Some(t) = source {
                title(&t.file);
                base_gain = t.gain;
                t.log_music(&mut j);
                nature.device().and_then(|sink| {
                    local(t, music, sink).or_else(|_| {
                        j.write("decode_failed", 0)?;
                        start(1, &mut j)
                    })
                })
            } else {
                start(
                    if continuous {
                        1 + ((state.generation - 1) % 2) as u8
                    } else {
                        track
                    },
                    &mut j,
                )
            };
            match result {
                Ok(v) => voice = Some(v),
                Err(e) => {
                    j.write("output_failed", track as i64)?;
                    if !continuous {
                        return Err(e);
                    }
                    interrupted = true;
                    state.pause(j.ms());
                    notify(world.update(j.ms(), false, current, &mut j));
                    deadline = None;
                    continue;
                }
            }
            let is_file = matches!(voice.as_ref().map(|v| &v.stream), Some(Output::File(..)));
            state.output_started(j.ms(), !is_file && download && igmp_core::assets::pending());
            j.write("source", i64::from(is_file))?;
            progress = 0;
            first = false;
            timeout_ms = j.ms() + 12_000;
        }
        if !state.paused
            && let (
                Some(engine),
                Some(Voice {
                    stream: Output::File(player, _),
                    flag,
                }),
            ) = (&mut remix, &voice)
        {
            for _ in 0..5 {
                if player.len() >= 5 {
                    break;
                }
                let Ok(data) = engine.block() else {
                    player.pause();
                    state.pause(now);
                    interrupted = true;
                    notify(802);
                    break;
                };
                let source = rodio::buffer::SamplesBuffer::new(
                    1.try_into()?,
                    igmp_core::remix::RATE.try_into()?,
                    data.to_vec(),
                );
                player.append(source);
                flag.store(flag.load(Ordering::Relaxed) % 254 + 1, Ordering::Relaxed);
                if engine.label() != shown {
                    shown = engine.label().to_owned();
                    title(std::path::Path::new(&shown));
                    j.write("s10_mix", state.generation as i64)?;
                }
                if player.len() == 0 {
                    break;
                }
            }
        }
        if let Some(v) = &voice {
            let f = v.status();
            if matches!(v.stream, Output::File(..)) {
                let beat = v.flag.load(Ordering::Relaxed);
                if beat != progress {
                    progress = beat;
                    timeout_ms = now + 12000;
                }
            }
            let timeout = !state.paused && f < 2 && now > timeout_ms;
            if timeout || f == 3 {
                j.write(
                    if timeout {
                        "output_timeout"
                    } else {
                        "device_error"
                    },
                    0,
                )?;
                if !continuous {
                    return Err("stream interrupted".into());
                }
                voice = None;
                deadline = None;
                state.pause(now);
                notify(world.update(now, false, current, &mut j));
                interrupted = true;
                continue;
            }
            if f != 0 && !first {
                first = true;
                if let Phase::Playing(track) = state.phase {
                    j.write(
                        if matches!(v.stream, Output::File(..)) {
                            "first_pull"
                        } else {
                            "first_callback"
                        },
                        track as i64,
                    )?;
                }
                if let Some(d) = deadline.take() {
                    j.write("late_ms", j.ms() as i64 - d as i64)?;
                }
            }
            if f == 2 && remix.is_none() && !state.paused {
                voice = None;
                let t = j.ms();
                if continuous {
                    notify(world.update(t, true, current, &mut j));
                }
                if let Some(gap) = state.complete(state.generation, t, continuous.then_some(rules))
                {
                    j.write("scheduled_ms", gap as i64)?;
                }
                j.write("drained", state.generation as i64)?;
                if state.phase == Phase::Gap {
                    deadline = Some(t + state.wait(t).unwrap_or(0));
                    j.write("gap_deadline", deadline.unwrap_or(t) as i64)?;
                }
            }
        }
        let label = if interrupted {
            6
        } else if state.paused {
            4
        } else {
            match state.phase {
                Phase::Idle => 0,
                Phase::Playing(_)
                    if voice
                        .as_ref()
                        .is_some_and(|v| matches!(v.stream, Output::File(..))) =>
                {
                    7
                }
                Phase::Playing(n) => i32::from(n),
                Phase::Gap => 3,
                Phase::Done => 5,
            }
        };
        if last != label {
            notify(label);
            last = label;
        }
        if lab && state.phase == Phase::Done {
            break;
        }
        let mut wake = None;
        if continuous
            && remix.is_none()
            && !state.paused
            && current.scene() != 1
            && matches!(state.phase, Phase::Playing(_) | Phase::Gap)
        {
            let clock = j.ms();
            if !enabled {
                if clock >= ambient_at {
                    nature = nature::Nature::default();
                    ambient_at = clock + world.environment(clock, current).until;
                    notify(world.snapshot(current));
                }
            } else if clock >= ambient_at {
                let frame = planner.poll(world.environment(clock, current));
                ambient_at = clock + frame.wait;
                notify(world.snapshot(current));
                if let Some(Voice {
                    stream: Output::File(_, sink),
                    ..
                }) = &voice
                {
                    nature.share(sink);
                }
                if nature.apply(frame, &mut library, current, &mut j).is_err() {
                    j.write("ambient_failed", 0)?;
                }
            }
            wake = Some(nature.expire(clock).unwrap_or(u64::MAX).min(ambient_at));
        } else {
            nature = nature::Nature::default();
            ambient_at = 0;
        }
        let mut delay = if state.paused {
            None
        } else if voice.is_some() {
            Some(if !first {
                15
            } else if matches!(voice.as_ref().map(|v| &v.stream), Some(Output::File(..))) {
                200
            } else {
                65
            })
        } else {
            state.wait(j.ms())
        };
        if let Some(next) = wake {
            delay = Some(delay.unwrap_or(u64::MAX).min(next.saturating_sub(j.ms())));
        }
        let cmd = if let Some(d) = delay {
            match rx.recv_timeout(Duration::from_millis(d)) {
                Ok(c) => c,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            }
        } else {
            match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            }
        };
        let t = j.ms();
        match cmd {
            Cmd::Play(interval) => {
                interrupted = false;
                if matches!(state.phase, Phase::Idle | Phase::Done) {
                    state = Session::new(interval);
                    if continuous {
                        state.repeat(0);
                    }
                    j.write("selected_gap_ms", interval as i64)?;
                }
                if state.paused
                    && let Some(v) = &voice
                {
                    v.resume()?;
                    timeout_ms = t + 12_000;
                }
                if continuous && remix.is_none() && state.paused {
                    notify(world.update(t, true, current, &mut j));
                }
                state.play(t);
                if let Some(w) = state.wait(t) {
                    deadline = Some(t + w);
                }
                j.write("play", 0)?;
            }
            Cmd::Pause => {
                if let Some(v) = &voice {
                    v.pause()?;
                }
                if continuous {
                    notify(world.update(t, false, current, &mut j));
                }
                state.pause(t);
                j.write("pause", 0)?;
            }
            Cmd::Music(percent) => {
                music = f32::from(percent) / 100.;
                if let Some(Voice {
                    stream: Output::File(player, _),
                    ..
                }) = &voice
                {
                    player.set_volume(base_gain * music);
                }
                j.write("music_percent", i64::from(percent))?;
            }
            Cmd::Ambient(on) => {
                enabled = on;
                ambient_at = 0;
                j.write("ambient_enabled", on.into())?;
            }
            Cmd::Game(on) => {
                if on == remix.is_some() {
                    notify(800 + i32::from(on));
                    continue;
                }
                let candidate = if on {
                    match igmp_core::remix::Player::open(
                        &assets_root.join("s10"),
                        fastrand::u64(..),
                    ) {
                        Ok(p) => Some(p),
                        Err(_) => {
                            notify(802);
                            j.write("s10_pack_error", 1)?;
                            continue;
                        }
                    }
                } else {
                    None
                };
                if !profile::lab() && profile::store("game", u8::from(on)).is_err() {
                    notify(802);
                    continue;
                }
                if on {
                    notify(world.update(t, false, current, &mut j));
                }
                voice = None;
                deadline = None;
                shown.clear();
                title(std::path::Path::new(""));
                remix = candidate;
                interrupted = false;
                download = !on && profile::online();
                if download {
                    igmp_core::assets::prepare(
                        assets_root.clone(),
                        external.clone(),
                        rules,
                        world.scene(rules),
                    );
                }
                state = Session::new(gap);
                state.repeat(0);
                state.play(t);
                notify(800 + i32::from(on));
                j.write("game", i64::from(on))?;
            }
            Cmd::Prepare => {
                download = continuous && remix.is_none() && profile::online();
                if download {
                    igmp_core::assets::prepare(
                        assets_root.clone(),
                        external.clone(),
                        rules,
                        world.scene(rules),
                    );
                }
            }
            Cmd::Rules(r) => {
                rules = Rules(r);
                if download {
                    igmp_core::assets::prepare(
                        assets_root.clone(),
                        external.clone(),
                        rules,
                        world.scene(rules),
                    );
                }
                j.write("rules", r as i64)?;
            }
            Cmd::Next => {
                if let Some(p) = &mut remix {
                    p.next_game();
                }
                interrupted = false;
                if continuous {
                    state.repeat(0);
                }
                voice = None;
                deadline = None;
                state.next();
                j.write("skip", 0)?;
            }
            Cmd::Exit => break,
        }
    }
    if continuous && state.phase != Phase::Idle {
        world.update(j.ms(), false, current, &mut j);
    }
    j.write("exit", 0)?;
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let (tx, rx) = mpsc::channel();
    if args.get(1).is_some_and(|a| a == "--lab") {
        let gap: u64 = args.get(2).ok_or("gap required")?.parse()?;
        if gap > 86_400_000 {
            return Err("gap out of range".into());
        }
        tx.send(Cmd::Play(gap))?;
        if let Some(ms) = args.get(3) {
            let t: u64 = ms.parse()?;
            if t > gap + 6000 {
                return Err("pause must precede the second track".into());
            }
            let control = tx.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(t));
                let _ = control.send(Cmd::Pause);
                std::thread::sleep(Duration::from_millis(gap.saturating_sub(t) + 15000));
                let _ = control.send(Cmd::Exit);
            });
        }
        return run(rx, &|_| {}, &|_| {}, gap, true);
    }
    #[cfg(feature = "ui")]
    return ui::launch(tx, rx);
    #[cfg(not(feature = "ui"))]
    Err("use --lab <ms>".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires IGMP_CATALOG_ROOTS with verified object directories"]
    fn catalog_music() {
        let roots = std::env::var_os("IGMP_CATALOG_ROOTS").expect("IGMP_CATALOG_ROOTS");
        let mut seen = std::collections::HashSet::new();
        for row in include_str!("../../core/src/pools.tsv").lines() {
            let mut fields = row.split_whitespace().skip(1);
            let kind: u8 = fields.next().unwrap().parse().unwrap();
            let id = fields.next().unwrap();
            if kind >= 12 || !seen.insert(id) {
                continue;
            }
            let path = std::env::split_paths(&roots)
                .map(|p| p.join(&id[..2]).join(id))
                .find(|p| p.is_file())
                .unwrap_or_else(|| panic!("missing {id}"));
            let stream = rodio::Decoder::try_from(std::fs::File::open(path).unwrap()).unwrap();
            let mut peak = 0f32;
            for sample in stream {
                assert!(sample.is_finite(), "{id}");
                peak = peak.max(sample.abs());
            }
            assert!(peak > 0.00001, "{id}");
        }
        eprintln!("{} music files decoded", seen.len());
        assert!(!seen.is_empty());
    }
    #[test]
    fn queuing_does_not_count_as_playback() {
        let flag = Arc::new(AtomicU8::new(0));
        let src = rodio::buffer::SamplesBuffer::new(
            1.try_into().unwrap(),
            24000.try_into().unwrap(),
            vec![0.1; 48000],
        );
        let mut stream = with_progress(src, flag.clone());
        assert_eq!(flag.load(Ordering::Relaxed), 0);
        assert!(stream.next().is_some());
        assert_eq!(flag.load(Ordering::Relaxed), 1);
        assert!(stream.nth(24000).is_some());
        assert_eq!(flag.load(Ordering::Relaxed), 2);
    }
}
