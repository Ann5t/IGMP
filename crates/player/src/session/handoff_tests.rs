//! A real signed package with an object arriving while a preview is playing.
use super::*;
use crate::{fixtures::Lab, library::Target, store::Store};
use serde_json::json;
use sha1::{Digest, Sha1};
use std::{fs, path::PathBuf};

struct Fixture {
    _lab: Lab,
    session: Session,
    path: PathBuf,
    pcm: Vec<u8>,
}
fn start(opt_in: bool) -> Fixture {
    fixture(opt_in, &["preview"])
}

fn fixture(opt_in: bool, tracks: &[&str]) -> Fixture {
    preview_fixture(opt_in, tracks, false)
}

fn preview_fixture(opt_in: bool, tracks: &[&str], low_pass: bool) -> Fixture {
    let lab = Lab::new();
    let mut cfg = lab.store.config().clone();
    cfg.origins = vec!["https://example.org".into()];
    let store = Store::new(cfg).unwrap();
    let pcm = 1024_i16.to_le_bytes().repeat(2400);
    let key = format!("{:x}", Sha1::digest(&pcm));
    let path = store.root().join("objects").join(&key[..2]).join(&key);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut release = lab.release("lake", 1, 1);
    let manifest = json!({
        "id":"lake","revision":1,"save_version":0,"next":{"en":"Next","zh":"下一首"},
        "program":{"type":"playlist","tracks":tracks,"gap_ms":1_200_000,"background":""},
        "assets":{
            "preview":{"format":"prepared","source":{"type":"library","file":lab.blob(&vec![0;4800])}},
            "full":{"format":"pcm","source":{"type":"object","origin":"https://example.org","sha1":key,"size":pcm.len()}}
        }
    });
    release.manifest = lab.blob(&serde_json::to_vec(&manifest).unwrap());
    release.required.push("objects-1".into());
    if opt_in {
        release.optional.push("preview-handoff-1".into());
    }
    if low_pass {
        release.optional.push("low-pass-1".into());
    }
    lab.publish(1, vec![release], vec![]);
    let cancel = Cancel::default();
    let index = store.refresh(&cancel).unwrap();
    let offer = store
        .offer(&index, &Default::default(), "lake", Target::Play)
        .unwrap();
    let terms = offer.release().terms().unwrap();
    let package = offer.prepare(Some(&terms), &cancel).unwrap();
    let mut session = Session::open(package, 1, 24_000, cancel).unwrap();
    session.take_started();
    let plan = Plan {
        batches: vec![Batch {
            at_frame: 0,
            actions: vec![Action::Play {
                lane: "music".into(),
                mode: Mode::Track,
                bus: Bus::Music,
                choices: vec![Choice::new("full", 1.), Choice::new("preview", 1.)],
                speed: 1.,
                fade_frames: 0,
                offset_frames: 0,
                balance: [1.; 2],
                motion: vec![],
                bed: None,
            }],
        }],
        ..Plan::default()
    };
    session
        .mixer
        .prepare(&plan, &session.package, false, &session.cancel)
        .unwrap();
    assert_eq!(session.take_started(), ["preview"]);
    Fixture {
        _lab: lab,
        session,
        path,
        pcm,
    }
}

#[test]
fn filtering_needs_opt_in_a_valid_cutoff_and_an_ordinary_loop() {
    for enabled in [false, true] {
        let mut fixture = preview_fixture(false, &["preview"], enabled);
        let s = &mut fixture.session;
        let mut render = |hz, mode| {
            let mut choice = Choice::new("preview", 0.5);
            choice.low_pass_hz = Some(hz);
            let action = Action::Play {
                lane: "band".into(),
                choices: vec![choice],
                mode,
                bus: Bus::Music,
                offset_frames: 0,
                fade_frames: 0,
                speed: 1.,
                balance: [1.; 2],
                motion: vec![],
                bed: None,
            };
            let plan = Plan {
                batches: vec![Batch {
                    at_frame: 0,
                    actions: vec![action],
                }],
                ..Plan::default()
            };
            s.mixer.prepare(&plan, &s.package, false, &s.cancel)
        };
        for (hz, mode) in [
            (79, Mode::Loop),
            (10_001, Mode::Loop),
            (3000, Mode::Shot),
            (3000, Mode::Track),
        ] {
            assert!(matches!(
                render(hz, mode),
                Err(Error::Invalid("loop low-pass"))
            ));
        }
        assert_eq!(render(3000, Mode::Loop).is_ok(), enabled);
        assert_eq!(s.take_started().len(), usize::from(enabled));
    }
}

fn completed_preview(s: &mut Session) {
    let mut buf = vec![];
    assert_eq!(s.render(4800, &mut buf).unwrap(), 2400);
    assert!(buf.iter().all(|v| *v == 0.));
    assert_eq!(s.idle_frames(), Some(0));
}

/// Keep the lab alive while the real transport worker resolves its cache.
pub(crate) fn late_track() -> (Lab, Session) {
    let Fixture {
        _lab,
        mut session,
        path,
        pcm,
    } = fixture(true, &["preview", "full"]);
    completed_preview(&mut session);
    assert_eq!(session.render(4800, &mut vec![]).unwrap(), 0);
    fs::write(path, pcm).unwrap();
    (_lab, session)
}

#[test]
fn one_ready_object_follows_the_preview_before_the_normal_gap() {
    let Fixture {
        mut session,
        path,
        pcm,
        _lab,
    } = start(true);
    completed_preview(&mut session);
    fs::write(path, pcm).unwrap();
    let mut buf = vec![];
    assert_eq!(session.render(4800, &mut buf).unwrap(), 2400);
    assert!(buf.iter().any(|v| *v > 0.));
    assert_eq!(session.take_started(), ["full"]);
    assert_eq!(session.render(4800, &mut buf).unwrap(), 0);
    assert_eq!(session.idle_frames(), Some(1200 * 24_000));
    assert_eq!(session.package.store.stats().external, 0);
}
#[test]
fn missing_corrupt_or_unrequested_alternatives_keep_the_declared_gap() {
    for (opt_in, arrived, valid) in [
        (true, false, false),
        (true, true, false),
        (false, true, true),
    ] {
        let Fixture {
            mut session,
            path,
            mut pcm,
            _lab,
        } = start(opt_in);
        completed_preview(&mut session);
        if arrived {
            if !valid {
                pcm[0] ^= 1;
            }
            fs::write(path, pcm).unwrap();
        }
        assert_eq!(session.render(4800, &mut vec![]).unwrap(), 0);
        assert!(session.take_started().is_empty());
        assert_eq!(session.idle_frames(), Some(1200 * 24_000));
        assert_eq!(session.package.store.stats().external, 0);
    }
}

#[test]
fn skipping_on_the_boundary_cannot_reopen_the_previous_track() {
    let Fixture {
        mut session,
        path,
        pcm,
        _lab,
    } = start(true);
    completed_preview(&mut session);
    fs::write(path, pcm).unwrap();
    session.skip().unwrap();
    assert_eq!(session.render(300, &mut vec![]).unwrap(), 300);
    assert_eq!(session.take_started(), ["preview"]);
    assert_eq!(session.metrics().events, 2);
}

#[test]
fn confirmed_late_object_resumes_only_its_preview_rest_once() {
    let Fixture {
        mut session,
        path,
        pcm,
        _lab,
    } = fixture(true, &["preview", "full"]);
    completed_preview(&mut session);
    assert_eq!(session.render(4800, &mut vec![]).unwrap(), 0);
    session.advance_silence(40 * 24_000).unwrap();
    let targets = session.preview_targets();
    assert!(targets.contains("full"));
    assert!(!targets.contains("other"));
    session.asset_ready("other");
    session.recover_preview().unwrap();
    assert_eq!(session.idle_frames(), Some(1160 * 24_000));
    fs::write(path, pcm).unwrap();
    session.asset_ready("full");
    assert!(!targets.contains("full"));
    // Receiving a download on a paused deck cannot start the track.
    assert!(session.take_started().is_empty());
    assert_eq!(session.idle_frames(), Some(1160 * 24_000));
    session.recover_preview().unwrap();
    assert_eq!(session.take_started(), ["full"]);
    let mut block = Vec::new();
    assert_eq!(session.render(4800, &mut block).unwrap(), 2400);
    assert!(block.iter().any(|v| *v > 0.));
    assert_eq!(session.render(4800, &mut block).unwrap(), 0);
    session.asset_ready("full");
    session.recover_preview().unwrap();
    assert_eq!(session.idle_frames(), Some(1200 * 24_000));
    assert!(session.take_started().is_empty());
    assert_eq!(session.package.store.stats().external, 0);
}

#[test]
fn delayed_notification_cannot_replace_a_new_selection() {
    let Fixture {
        mut session,
        path,
        pcm,
        _lab,
    } = start(true);
    completed_preview(&mut session);
    assert_eq!(session.render(4800, &mut vec![]).unwrap(), 0);
    session.skip().unwrap();
    assert_eq!(session.take_started(), ["preview"]);
    fs::write(path, pcm).unwrap();
    session.asset_ready("full");
    session.recover_preview().unwrap();
    assert!(session.take_started().is_empty());
    assert!(!session.preview_targets().contains("full"));
}
