//! End-to-end muted playback. Uses actual approved local packages, the normal
//! decoder and mixer; no hardware, application data or network access.
//! `audition <out> [--import <id> <stereo-fixture.wav>] [seconds] [origins/roots...]`
//! The fixture is a paired opening with constant samples (-4096, 8192).
use igmp_player::{
    catalog::{Program, Source},
    library::{Profile, Target},
    session::Session,
    store::{Address, Cancel, Config, Store},
};
use std::{error::Error, fs, path::PathBuf, time::Instant};

fn main() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(std::env::args_os().nth(1).expect("paired out/"));
    let mut args = std::env::args().skip(2).peekable();
    let fixture = if args.next_if(|a| a == "--import").is_some() {
        let id = args.next().ok_or("missing fixture package id")?;
        let path = PathBuf::from(args.next().ok_or("missing fixture WAV")?);
        Some((id, path))
    } else {
        None
    };
    let seconds = args.next().unwrap_or("180".into()).parse::<u64>()?;
    let data = tempfile::tempdir()?;
    let mut cfg = Config::new(
        data.path().into(),
        Address::Local(root.join("library")),
        &fs::read_to_string(root.join("public.hex"))?,
    )?;
    cfg.offline = true;
    let (origins, roots): (Vec<_>, _) = args.partition(|s| s.starts_with("https://"));
    cfg.origins = origins;
    cfg.object_roots = roots.into_iter().map(PathBuf::from).collect();
    let store = Store::new(cfg)?;
    let cancel = Cancel::default();
    let idx = store.refresh(&cancel)?;
    let mut profile = Profile::load(&store)?;
    let mut releases = idx.catalog().items();
    if let Some((id, _)) = &fixture {
        releases.retain(|r| &r.id == id);
        if releases.is_empty() {
            return Err(format!("fixture package not found: {id}").into());
        }
    }
    for release in &releases {
        let t = Instant::now();
        let offer = store.offer(&idx, &profile, &release.id, Target::Play)?;
        let pack = offer.prepare(release.terms().as_deref(), &cancel)?;
        let import = if let Some((_, path)) = &fixture {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("invalid fixture name")?;
            fs::copy(path, pack.imports().join(name))?;
            Some(name)
        } else {
            None
        };
        let mut s = Session::open(pack, 383, 48000, Cancel::default())?;
        render(&mut s, &mut profile, t, seconds, import)?;
        assert_eq!(store.stats().external, 0);
    }
    let loaded = Profile::load(&store)?;
    assert_eq!(loaded.active, profile.active);
    assert_eq!(loaded.installed.len(), releases.len());
    Ok(())
}

// The paired S10 opening uses gain 0.20 and a 125 ms linear fade.
// Validate the complete second, including the interior of every render block.
fn check_opening(block: &[f32], before: u64, rate: u32) -> Result<(), String> {
    let fade = f64::from(rate) / 8.;
    for (i, &[left, right]) in block.as_chunks::<2>().0.iter().enumerate() {
        let frame = before + i as u64;
        let level = (frame as f64 / fade).min(1.) as f32;
        let near = |sample: f32, target: f32| (sample - target * level).abs() <= 1e-6;
        if !near(left, -0.025) || !near(right, 0.05) {
            return Err(format!(
                "incorrect opening at frame {frame}: {left}, {right}"
            ));
        }
    }
    Ok(())
}

fn render(
    s: &mut Session,
    profile: &mut Profile,
    t: Instant,
    seconds: u64,
    import: Option<&str>,
) -> Result<(), Box<dyn Error>> {
    let target = seconds
        .checked_mul(u64::from(s.rate()))
        .filter(|n| *n > 0)
        .ok_or("invalid duration")?;
    let pack = s.package().clone();
    let release = pack.release();
    let cancel = Cancel::default();
    assert!(s.confirm_output(profile).is_err());
    let first = s.take_started();
    let sources = first
        .iter()
        .map(|id| pack.asset(id).map(|asset| &asset.source))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(name) = import {
        let paired = sources.len() == 2
            && sources
                .iter()
                .all(|source| matches!(source, Source::Import { name: file } if file == name));
        if !paired {
            return Err(format!(
                "{} expected paired import {name}, started {first:?}",
                release.id
            )
            .into());
        }
    }
    let mut block = Vec::new();
    let mut peak = 0f32;
    let mut squares = 0f64;
    let mut count = 0u64;
    let mut tracks = first.len();
    let mut official = sources
        .iter()
        .filter(|source| matches!(source, Source::Object { .. }))
        .count();
    let mut consecutive_zero_frame_dispatches = 0;
    let mut max_voices = 0;
    let mut prefetched = 0;
    let mut first_us = 0;
    let mut backlog = 0;
    let mut wall = 0u128;
    while s.frame() < target {
        let before = s.frame();
        let remaining = target - before;
        let start = Instant::now();
        match s.idle_frames() {
            Some(0) => {
                let frames = s.render(remaining.min(4800) as usize, &mut block)?;
                wall += start.elapsed().as_nanos();
                if block.len() != 2 * frames {
                    return Err(format!(
                        "{} incomplete block at {before}/{target} frames",
                        release.id
                    )
                    .into());
                }
                if frames > 0 && count == 0 {
                    first_us = t.elapsed().as_micros();
                    s.confirm_output(profile)?;
                }
                if let Some(name) = import {
                    check_opening(&block, before, s.rate()).map_err(|e| format!("{name}: {e}"))?;
                }
                count += frames as u64;
                for v in &block {
                    peak = peak.max(v.abs());
                    squares += f64::from(*v) * f64::from(*v);
                }
            }
            Some(_) if import.is_some() => {
                return Err(
                    format!("unexpected silence in stereo opening at frame {before}").into(),
                );
            }
            Some(gap) => {
                s.advance_silence(gap.min(remaining))?;
                wall += start.elapsed().as_nanos();
            }
            None => {
                return Err(
                    format!("{} stopped early at {before}/{target} frames", release.id).into(),
                );
            }
        }
        if s.frame() == before {
            consecutive_zero_frame_dispatches += 1;
            if consecutive_zero_frame_dispatches > 100 {
                return Err(format!("{} stalled at {before}/{target} frames", release.id).into());
            }
        } else {
            consecutive_zero_frame_dispatches = 0;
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
    s.save(profile)?;
    let metrics = s.metrics();
    if s.frame() != target
        || metrics.rendered != count
        || count.checked_add(metrics.silent) != Some(target)
    {
        return Err(format!(
            "{} incomplete render at {}/{target} frames: {count} audio, {} silent",
            release.id,
            s.frame(),
            metrics.silent
        )
        .into());
    }
    let rms = (squares / (2. * count as f64)).sqrt();
    println!(
        "{} r{} first={first:?} program={} frames={target} first_block_us={first_us} ready={prefetched} unavailable={backlog} starts={tracks} external_cache={official} max_voices={max_voices} peak={peak:.5} rms={rms:.6} render_ms={} metrics={metrics:?}",
        release.id,
        release.revision,
        if matches!(pack.manifest().program, Program::Wasm { .. }) {
            "wasm"
        } else {
            "playlist"
        },
        wall / 1_000_000
    );
    if metrics.rejected > 0 || count == 0 || rms < 0.000001 || peak > 1. || metrics.clipped > 0 {
        return Err("audio validation failed".into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;

#[cfg(test)]
mod tests {
    use super::*;
    use common::Lab;
    use serde_json::json;

    #[test]
    fn paired_audio_fails_on_a_single_dropped_or_swapped_interior_frame() {
        let mut block = [-0.025, 0.05].repeat(4800);
        check_opening(&block, 9600, 48_000).unwrap();
        for bad in [[0., 0.], [0.05, -0.025], [-0.0025, 0.005], [f32::NAN, 0.05]] {
            block[4170..4172].copy_from_slice(&bad);
            assert!(
                check_opening(&block, 9600, 48_000)
                    .unwrap_err()
                    .contains("11685")
            );
        }
        check_opening(&[0., 0.], 0, 48_000).unwrap();
        assert!(check_opening(&[0., 0.], 1, 48_000).is_err());
    }

    fn open(lab: &Lab, program: serde_json::Value) -> (Session, Profile) {
        let mut release = lab.release("brief", 1, 0);
        let bytes = fs::read(lab.location(&release.manifest)).unwrap();
        let mut manifest: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        if program["type"] == "wasm" {
            release.required = vec!["wasm-1".into()];
        }
        manifest["program"] = program;
        release.manifest = lab.blob(&serde_json::to_vec(&manifest).unwrap());
        let index = lab.index(1, vec![release]);
        let profile = Profile::load(&lab.store).unwrap();
        let pack = lab
            .store
            .offer(&index, &profile, "brief", Target::Play)
            .unwrap()
            .prepare(None, &Cancel::default())
            .unwrap();
        let session = Session::open(pack, 383, 48000, Cancel::default()).unwrap();
        (session, profile)
    }

    #[test]
    fn audible_track_without_a_follow_up_fails_a_longer_audition() {
        // Play one second on Open, then return an empty plan on Ended and Checkpoint.
        let reply = r#"{"batches":[{"at_frame":0,"actions":[{"op":"play","lane":"tone","choices":[{"asset":"song","gain":1.0}],"mode":"track","bus":"music","offset_frames":0,"fade_frames":0,"speed":1.0,"balance":[1.0,1.0]}]}]}"#;
        let span = (16_u64 << 32) | reply.len() as u64;
        let guest = wat::parse_str(format!(
            r#"(module
                (memory (export "memory") 1)
                (data (i32.const 0) "{{}}")
                (data (i32.const 16) {reply:?})
                (global $reply (mut i64) (i64.const {span}))
                (func (export "igmp_input") (param i32) (result i32) i32.const 4096)
                (func (export "igmp_step") (result i64)
                    global.get $reply i64.const 2 global.set $reply))"#
        ))
        .unwrap();
        let lab = Lab::new();
        let (mut s, mut profile) = open(&lab, json!({"type":"wasm", "file":lab.blob(&guest)}));
        let error = render(&mut s, &mut profile, Instant::now(), 2, None).unwrap_err();
        let message = error.to_string();
        assert!(
            message.contains("brief") && message.contains("48000/96000"),
            "{message}"
        );
    }

    #[test]
    fn a_gap_counts_toward_the_exact_frame_limit() {
        let lab = Lab::new();
        let program = json!({"type":"playlist","tracks":["song"],"gap_ms":13,"background":""});
        let (mut s, mut profile) = open(&lab, program);
        render(&mut s, &mut profile, Instant::now(), 2, None).unwrap();
        assert_eq!(s.frame(), 96000);
        assert_eq!(s.metrics().silent, 624);
        assert_eq!(s.metrics().rendered, 95376);
    }
}
