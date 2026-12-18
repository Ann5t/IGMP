//! End-to-end muted playback. Uses actual approved local packages, the normal
//! decoder and mixer; no hardware, application data or network access.
use igmp_player::{
    catalog::{Program, Source},
    library::{Profile, Target},
    session::Session,
    store::{Address, Cancel, Config, Store},
};
use std::{error::Error, fs, path::PathBuf, time::Instant};

fn main() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(std::env::args_os().nth(1).expect("paired out/"));
    let seconds = std::env::args()
        .nth(2)
        .unwrap_or("180".into())
        .parse::<u64>()?;
    let data = tempfile::tempdir()?;
    let mut cfg = Config::new(
        data.path().into(),
        Address::Local(root.join("library")),
        &fs::read_to_string(root.join("public.hex"))?,
    )?;
    cfg.offline = true;
    cfg.origins = std::env::args()
        .skip(3)
        .filter(|s| s.starts_with("https://"))
        .collect();
    cfg.object_roots = std::env::args()
        .skip(3)
        .filter(|s| !s.starts_with("https://"))
        .map(PathBuf::from)
        .collect();
    let store = Store::new(cfg)?;
    let cancel = Cancel::default();
    let idx = store.refresh(&cancel)?;
    let mut profile = Profile::load(&store)?;
    for release in idx.catalog().items() {
        let t = Instant::now();
        let offer = store.offer(&idx, &profile, &release.id, Target::Play)?;
        let pack = offer.prepare(release.terms().as_deref(), &cancel)?;
        let mut s = Session::open(pack.clone(), 383, 48000, Cancel::default())?;
        assert!(s.confirm_output(&mut profile).is_err());
        let first = s.take_started();
        let mut block = Vec::new();
        let mut peak = 0f32;
        let mut squares = 0f64;
        let mut count = 0;
        let mut tracks = first.len();
        let mut official = first
            .iter()
            .filter(|id| matches!(pack.asset(id).unwrap().source, Source::Object { .. }))
            .count();
        let mut loops = 0;
        let mut max_voices = 0;
        let mut prefetched = 0;
        let mut first_us = 0;
        let mut backlog = 0;
        let mut wall = 0u128;
        while s.elapsed_ms() < seconds * 1000 {
            loops += 1;
            if loops > seconds * 200 + 100 {
                return Err("stalled session".into());
            }
            let start = Instant::now();
            match s.idle_frames() {
                Some(0) => {
                    let frames = s.render(4800, &mut block)?;
                    wall += start.elapsed().as_nanos();
                    if frames == 0 {
                        continue;
                    }
                    if count == 0 {
                        first_us = t.elapsed().as_micros();
                        s.confirm_output(&mut profile)?;
                    }
                    count += frames;
                    for v in &block {
                        peak = peak.max(v.abs());
                        squares += f64::from(*v) * f64::from(*v);
                    }
                }
                Some(gap) => {
                    s.advance_silence(gap.min(seconds * 48000 - s.frame()))?;
                    wall += start.elapsed().as_nanos();
                }
                None => break,
            }
            max_voices = max_voices.max(s.voices());
            for key in s.take_started() {
                tracks += 1;
                if matches!(pack.asset(&key)?.source, Source::Object { .. }) {
                    official += 1;
                }
            }
            for key in s.take_prefetch() {
                if pack.resolve(&key, true, &cancel).is_ok() {
                    prefetched += 1;
                } else {
                    backlog += 1;
                }
            }
        }
        s.save(&mut profile)?;
        let metrics = s.metrics();
        let rms = (squares / (2 * count) as f64).sqrt();
        println!(
            "{} r{} first={first:?} program={} first_block_us={first_us} ready={prefetched} unavailable={backlog} starts={tracks} external_cache={official} max_voices={max_voices} peak={peak:.5} rms={rms:.6} render_ms={} metrics={metrics:?}",
            release.id,
            release.revision,
            if matches!(pack.manifest().program, Program::Wasm { .. }) {
                "wasm"
            } else {
                "playlist"
            },
            wall / 1_000_000
        );
        if metrics.rejected > 0 || count == 0 || rms < 0.000001 || peak > 1. || metrics.clipped > 0
        {
            return Err("audio validation failed".into());
        }
        assert_eq!(store.stats().external, 0);
    }
    let loaded = Profile::load(&store)?;
    assert_eq!(loaded.active, profile.active);
    assert_eq!(loaded.installed.len(), idx.catalog().items().len());
    Ok(())
}
