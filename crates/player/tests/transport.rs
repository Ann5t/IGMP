mod common;
#[path = "common/host.rs"]
mod host;
use common::Lab;
use host::{Host, consume};
use igmp_player::{
    library::{Profile, Target},
    transport::{Command, Phase, Problem},
};
use std::time::{Duration, Instant};

#[test]
fn pause_cancels_a_handoff_before_output_and_old_callbacks_cannot_resume() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("a", 1, 0), lab.release("b", 2, 0)]);
    let h = Host::new(&lab.store);
    h.select("a");
    let mut a = h.device();
    assert!(Profile::load(&lab.store).unwrap().active.is_none());
    let first = consume(&mut a);
    assert!(first > 0.);
    h.until(|s| s.playing() && s.current.as_ref().unwrap().id == "a");
    h.select("b");
    let mut trial = h.device();
    assert_eq!(consume(&mut a), 0.);
    h.controller.send(Command::Pause);
    let saved = h.until(|s| s.phase == Phase::Paused);
    assert_eq!(saved.current.unwrap().id, "a");
    assert_eq!(consume(&mut trial), 0.);
    assert_eq!(
        Profile::load(&lab.store).unwrap().active.as_deref(),
        Some("a")
    );
    h.controller.send(Command::Next);
    h.until(|s| s.phase == Phase::Paused);
    assert!(h.outputs.try_recv().is_err());
    h.controller.send(Command::Play);
    let mut resumed = h.device();
    assert_eq!(consume(&mut resumed), first);
    h.until(|s| s.playing());
    h.controller.send(Command::Interrupt);
    h.until(|s| s.phase == Phase::Paused);
    assert_eq!(consume(&mut resumed), 0.);
    h.controller.send(Command::Play);
    h.until(|s| s.playing());
    assert_eq!(consume(&mut resumed), first);
    h.select("b");
    let mut next = h.device();
    assert_eq!(consume(&mut next), first * 2.);
    h.until(|s| s.current.as_ref().is_some_and(|v| v.id == "b"));
    assert_eq!(
        Profile::load(&lab.store).unwrap().active.as_deref(),
        Some("b")
    );
}

#[test]
fn a_stale_confirmation_never_authorizes_the_next_selection() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("a", 1, 1), lab.release("b", 2, 2)]);
    let h = Host::new(&lab.store);
    let initial = lab.store.stats().library;
    h.select("a");
    let a = h.until(|s| s.consent.is_some()).consent.unwrap();
    h.select("b");
    let b = h
        .until(|s| s.consent.as_ref().is_some_and(|n| n.title.en == "b"))
        .consent
        .unwrap();
    h.controller.send(Command::Confirm(a.ticket));
    h.controller.send(Command::Cancel);
    h.until(|s| s.consent.is_none());
    assert_eq!(initial, lab.store.stats().library);
    assert!(h.outputs.try_recv().is_err());
    h.select("b");
    let new = h.until(|s| s.consent.is_some()).consent.unwrap();
    assert_ne!(new.ticket, b.ticket);
    h.controller.send(Command::Confirm(new.ticket));
    let mut reader = h.device();
    consume(&mut reader);
    h.until(|s| s.playing());
    assert!(
        !Profile::load(&lab.store)
            .unwrap()
            .installed
            .contains_key("a")
    );
}

#[test]
fn refresh_rejects_stale_ui_actions_and_dismisses_withdrawn_consent() {
    let lab = Lab::new();
    let first = lab.release("a", 1, 1);
    lab.index(1, vec![first.clone()]);
    let h = Host::new(&lab.store);
    h.select("a");
    let ticket = h.until(|s| s.consent.is_some()).consent.unwrap().ticket;
    let second = lab.release("a", 2, 0);
    lab.publish(2, vec![second], vec![first.manifest.sha256]);
    h.controller.send(Command::Refresh);
    let refreshed = h.until(|s| s.catalog_sequence == 2);
    assert!(refreshed.consent.is_none());
    assert_eq!(refreshed.problem, Some(Problem::Incompatible));
    h.controller.send(Command::Confirm(ticket));
    h.controller
        .send(Command::FromCatalog(1, "a".into(), Target::Play));
    h.controller.send(Command::Language(true));
    let stale = h.until(|s| s.zh);
    assert!(stale.loading.is_none() && stale.current.is_none());
    assert!(h.outputs.try_recv().is_err());
    h.controller
        .send(Command::FromCatalog(2, "a".into(), Target::Play));
    let mut a = h.device();
    assert!(consume(&mut a) > 0.);
    assert_eq!(h.until(|s| s.playing()).current.unwrap().revision, 2);
}

#[test]
fn failed_device_before_confirmation_recovers_the_old_deck() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("a", 1, 0), lab.release("b", 2, 0)]);
    let h = Host::new(&lab.store);
    h.select("a");
    let mut a = h.device();
    let level = consume(&mut a);
    h.until(|s| s.playing());
    h.select("b");
    let mut b = h.device();
    b.fault().signal();
    let failed = h.until(|s| s.problem == Some(Problem::Device));
    assert_eq!(failed.current.unwrap().id, "a");
    assert_eq!(consume(&mut b), 0.);
    assert_eq!(consume(&mut h.device()), level);
}

#[test]
fn muted_effects_only_opening_keeps_the_old_output_and_can_retry() {
    let lab = Lab::new();
    let mut rain = lab.release("rain", 2, 0);
    let reply = serde_json::json!({"batches":[{"at_frame":0,"actions":[{
        "op":"play","lane":"rain","choices":[{"asset":"song","gain":1.0}],
        "mode":"loop","bus":"effects","offset_frames":0,"fade_frames":0,
        "speed":1.0,"balance":[1.0,1.0]
    }]}]})
    .to_string();
    let span = (16_u64 << 32) | reply.len() as u64;
    let module = wat::parse_str(format!(
        r#"(module
            (memory (export "memory") 1)
            (data (i32.const 16) "{}")
            (func (export "igmp_input") (param i32) (result i32) i32.const 4096)
            (func (export "igmp_step") (result i64) i64.const {span}))"#,
        reply.replace('"', "\\\"")
    ))
    .unwrap();
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(lab.location(&rain.manifest)).unwrap()).unwrap();
    manifest["program"] = serde_json::json!({"type":"wasm","file":lab.blob(&module)});
    rain.required = vec!["wasm-1".into(), "frames-1".into()];
    rain.manifest = lab.blob(&serde_json::to_vec(&manifest).unwrap());
    lab.index(1, vec![lab.release("lake", 1, 0), rain]);
    let h = Host::new(&lab.store);
    h.controller.send(Command::Effects(0));
    h.select("lake");
    let mut original = h.device();
    let sample = consume(&mut original);
    assert!(sample > 0.);
    h.until(|s| s.playing());
    h.select("rain");
    let failed = h.until(|s| s.problem == Some(Problem::Program));
    assert!(failed.loading.is_none() && failed.playing());
    assert_eq!(failed.current.unwrap().id, "lake");
    assert_eq!(consume(&mut original), sample);
    assert!(h.outputs.try_recv().is_err());
    h.controller.send(Command::Effects(100));
    h.controller.send(Command::Retry);
    let mut rain = h.device();
    assert!(consume(&mut rain) > 0.);
    h.until(|s| s.current.as_ref().is_some_and(|v| v.id == "rain") && s.problem.is_none());
}

#[test]
fn losing_a_device_during_playback_requires_an_explicit_resume() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("a", 1, 0)]);
    let h = Host::new(&lab.store);
    h.select("a");
    let mut a = h.device();
    consume(&mut a);
    h.until(|s| s.playing());
    a.fault().signal();
    h.until(|s| s.problem == Some(Problem::Device) && s.phase == Phase::Paused);
    assert_eq!(consume(&mut a), 0.);
    assert!(h.outputs.try_recv().is_err());
    h.controller.send(Command::Play);
    assert!(consume(&mut h.device()) > 0.);
}

/// Real wall time, no virtual clock. The first short track is consumed from a
/// simulated callback. Then neither the host nor the test polls for completion.
#[test]
#[ignore = "wall-clock acceptance check: one silent twenty-minute interval"]
fn twenty_minute_rest_reopens_the_device_on_its_own() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("rest", 1, 0)]);
    let host = Host::new(&lab.store);
    host.select("rest");
    let mut reader = host.device();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(50));
        assert!(consume(&mut reader) > 0.);
    }
    let then = Instant::now();
    host.until(|s| s.phase == Phase::Gap);
    let mut next = host
        .outputs
        .recv_timeout(Duration::from_secs(1215))
        .expect("automatic wake");
    let delay = then.elapsed();
    assert!((1199.5..=1215.).contains(&delay.as_secs_f64()), "{delay:?}");
    assert_eq!(consume(&mut reader), 0.);
    assert!(consume(&mut next) > 0.);
    host.until(|s| s.phase == Phase::Playing);
    host.controller.send(Command::Stop);
    host.until(|s| s.phase == Phase::Idle);
    println!("silence then automatic reopen: {delay:?}");
}

#[test]
fn retry_assets_clears_only_the_prefetch_problem() {
    for (failure, remaining) in [
        (Problem::Integrity, None),
        (Problem::Storage, None),
        (Problem::Integrity, Some(Problem::Integrity)),
        (Problem::Storage, Some(Problem::Device)),
    ] {
        let lab = Lab::new();
        let mut lake = lab.release("lake", 1, 0);
        let other = lab.release("other", 2, 1);
        let samples = 512_i16.to_le_bytes().repeat(1024);
        let extra = lab.blob(&samples);
        let path = lab.location(&extra);
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(lab.location(&lake.manifest)).unwrap()).unwrap();
        manifest["assets"]["extra"] = serde_json::json!({
            "format":"pcm","source":{"type":"library","file":extra}
        });
        manifest["preload"] = serde_json::json!(["extra"]);
        lake.manifest = lab.blob(&serde_json::to_vec(&manifest).unwrap());
        if failure == Problem::Storage {
            std::fs::remove_file(&path).unwrap();
        } else {
            std::fs::write(&path, b"corrupt").unwrap();
        }
        std::fs::write(lab.location(&other.manifest), b"bad manifest").unwrap();
        lab.index(1, vec![lake, other]);
        let h = Host::new(&lab.store);
        h.select("lake");
        let mut audio = h.device();
        assert!(consume(&mut audio) > 0.);
        let failed = h.until(|s| s.progress.missing == 1 && s.problem.is_some());
        assert_eq!(failed.problem, Some(failure));
        if remaining == Some(Problem::Device) {
            audio.fault().signal();
            h.until(|s| s.phase == Phase::Paused && s.problem == remaining);
        } else if remaining == Some(Problem::Integrity) {
            // A later selection can fail with the very same code.
            h.select("other");
            let ticket = h.until(|s| s.consent.is_some()).consent.unwrap().ticket;
            h.controller.send(Command::Confirm(ticket));
            h.until(|s| s.consent.is_none() && s.loading.is_none() && s.problem == remaining);
        }
        std::fs::write(&path, &samples).unwrap();
        h.controller.send(Command::RetryAssets("lake".into(), 1));
        let ready = h.until(|s| s.progress.ready());
        assert_eq!(ready.problem, remaining);
        assert_eq!(ready.current.unwrap().id, "lake");
    }
}

#[test]
fn retry_reopens_the_selection_after_a_failed_download() {
    let lab = Lab::new();
    let release = lab.release("lake", 1, 1);
    let path = lab.location(&release.manifest);
    lab.index(1, vec![release]);
    let body = std::fs::read(&path).unwrap();
    std::fs::write(&path, b"truncated").unwrap();
    let host = Host::new(&lab.store);
    host.select("lake");
    let prompt = host.until(|s| s.consent.is_some()).consent.unwrap();
    host.controller.send(Command::Confirm(prompt.ticket));
    let failed = host.until(|s| s.problem.is_some());
    assert!(failed.current.is_none() && failed.loading.is_none());
    assert!(Profile::load(&lab.store).unwrap().installed.is_empty());

    std::fs::write(path, body).unwrap();
    host.controller.send(Command::Retry);
    let resuming = host.until(|s| s.loading.is_some() || s.consent.is_some());
    assert_eq!(resuming.loading.as_deref(), Some("lake"));
    assert!(resuming.consent.is_none());
    let mut output = host.device();
    assert!(consume(&mut output) > 0.);
    assert_eq!(host.until(|s| s.playing()).current.unwrap().revision, 1);
}

#[test]
fn retry_after_first_device_open_failed_uses_the_uncommitted_selection() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("lake", 1, 1)]);
    let h = Host::new(&lab.store);
    h.select("lake");
    let prompt = h.until(|s| s.consent.is_some()).consent.unwrap();
    h.controller.send(Command::Confirm(prompt.ticket));
    let mut device = h.device();
    device.fault().signal();
    h.until(|s| s.problem == Some(Problem::Device) && s.loading.is_none());
    assert_eq!(consume(&mut device), 0.);
    assert!(Profile::load(&lab.store).unwrap().active.is_none());
    h.controller.send(Command::Retry);
    let mut replacement = h.device();
    assert!(consume(&mut replacement) > 0.);
    h.until(|s| s.playing() && s.problem.is_none());
    assert_eq!(
        Profile::load(&lab.store).unwrap().active.as_deref(),
        Some("lake")
    );
}

#[test]
fn a_replaced_notice_is_presented_again_and_old_retry_cannot_confirm_it() {
    let lab = Lab::new();
    let first = lab.release("lake", 1, 1);
    let path = lab.location(&first.manifest);
    lab.index(1, vec![first.clone()]);
    std::fs::write(&path, b"incomplete").unwrap();
    let h = Host::new(&lab.store);
    h.select("lake");
    let old = h.until(|s| s.consent.is_some()).consent.unwrap();
    h.controller.send(Command::Confirm(old.ticket));
    h.until(|s| s.problem == Some(Problem::Integrity));
    lab.publish(2, vec![first, lab.release("lake", 2, 2)], vec![]);
    h.controller.send(Command::Refresh);
    h.until(|s| s.catalog_sequence == 2);
    let requests = lab.store.stats().library;

    h.controller.send(Command::Retry);
    let next = h.until(|s| s.consent.is_some() || s.problem.is_some());
    let notice = next.consent.expect("ask about the changed notice");
    assert_eq!(notice.notice.version, 2);
    h.controller.send(Command::Confirm(old.ticket));
    h.controller.send(Command::Retry);
    h.controller.send(Command::Language(true));
    let pending = h.until(|s| s.zh);
    assert_eq!(pending.consent, Some(notice.clone()));
    assert_eq!(lab.store.stats().library, requests);
    h.controller.send(Command::Confirm(notice.ticket));
    let mut device = h.device();
    assert!(consume(&mut device) > 0.);
    assert_eq!(h.until(|s| s.playing()).current.unwrap().revision, 2);
}

#[test]
fn unrelated_refresh_keeps_the_open_notice_bound_to_the_same_release() {
    let lab = Lab::new();
    let lake = lab.release("lake", 1, 1);
    lab.index(1, vec![lake.clone()]);
    let h = Host::new(&lab.store);
    h.select("lake");
    let original = h.until(|s| s.consent.is_some()).consent.unwrap();
    lab.publish(2, vec![lake, lab.release("sun", 1, 0)], vec![]);
    h.controller.send(Command::Refresh);
    let updated = h.until(|s| s.catalog_sequence == 2);
    assert_eq!(updated.consent, Some(original.clone()));
    h.controller.send(Command::Confirm(original.ticket));
    let mut output = h.device();
    assert!(consume(&mut output) > 0.);
    assert_eq!(h.until(|s| s.playing()).current.unwrap().revision, 1);
}

#[test]
fn retry_can_reopen_a_lost_device_without_reselecting_a_playing_session() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("lake", 1, 0)]);
    let h = Host::new(&lab.store);
    h.select("lake");
    let mut output = h.device();
    assert!(consume(&mut output) > 0.);
    h.until(|s| s.playing() && s.progress.ready());
    output.fault().signal();
    h.until(|s| s.problem == Some(Problem::Device) && s.phase == Phase::Paused);
    let count = lab.store.stats().library;
    h.controller.send(Command::Retry);
    let mut fresh = h.device();
    assert!(consume(&mut fresh) > 0.);
    assert_eq!(consume(&mut output), 0.);
    h.until(|s| s.playing() && s.problem.is_none());
    assert_eq!(lab.store.stats().library, count);
}

#[test]
fn stopping_or_switching_during_a_long_rest_includes_the_rest_in_the_last_checkpoint() {
    for switch in [false, true] {
        let lab = Lab::new();
        lab.index(1, vec![lab.release("a", 1, 0), lab.release("b", 1, 0)]);
        let mut h = Host::new(&lab.store);
        h.select("a");
        let mut reader = h.device();
        // Wait for the first output to be committed before consuming the
        // remaining 50 ms blocks faster than real time.
        assert!(consume(&mut reader) > 0.);
        h.until(|s| s.phase == Phase::Playing);
        for _ in 1..20 {
            std::thread::sleep(Duration::from_millis(12));
            assert!(consume(&mut reader) > 0.);
        }
        h.until(|s| s.phase == Phase::Gap);
        // Confirm that the worker has received the last callback and has
        // parked for the long gap before measuring a quiet stretch.
        std::thread::sleep(Duration::from_millis(140));
        h.controller.send(Command::Language(true));
        h.until(|s| s.zh);
        std::thread::sleep(Duration::from_millis(340));
        let event = if switch {
            h.select("b");
            let mut next = h.device();
            assert!(consume(&mut next) > 0.0);
            h.until(|s| s.current.as_ref().is_some_and(|v| v.id == "b"));
            "suspended"
        } else {
            h.controller.send(Command::Stop);
            h.until(|s| s.phase == Phase::Idle);
            "stopped"
        };
        h.controller.close();
        let diagnostics = lab.temp.path().join("data/diagnostics");
        let file = std::fs::read_dir(diagnostics)
            .unwrap()
            .flatten()
            .find(|p| p.path().extension().is_some_and(|x| x == "jsonl"))
            .unwrap();
        let last = std::fs::read_to_string(file.path())
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
            .find(|r| r["event"] == event && r["value"]["pack"] == "a")
            .unwrap();
        let stats = &last["value"];
        assert_eq!(stats["consumed"], 48000);
        assert!(stats["silent"].as_u64().unwrap() >= 300 * 48, "{last}");
        assert!(stats["active_ms"].as_u64().unwrap() >= 1300, "{last}");
    }
}

#[test]
fn a_short_gap_keeps_the_same_device_and_no_new_callback_is_required() {
    let lab = Lab::new();
    let mut release = lab.release("lake", 1, 0);
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(lab.location(&release.manifest)).unwrap()).unwrap();
    // Fit the first track in one 50 ms callback. A simulated device running
    // faster than real time must not race the initial profile write. A different
    // level on the next track also distinguishes it from leftover audio.
    let intro = lab.blob(&512_i16.to_le_bytes().repeat(1200));
    release.download_bytes += intro.size;
    manifest["assets"]["intro"] = serde_json::json!({
        "format": "pcm", "source": {"type": "library", "file": intro}
    });
    manifest["program"]["tracks"] = serde_json::json!(["intro", "song"]);
    manifest["program"]["gap_ms"] = 300.into();
    release.manifest = lab.blob(&serde_json::to_vec(&manifest).unwrap());
    lab.index(1, vec![release]);
    let h = Host::new(&lab.store);
    h.select("lake");
    let mut reader = h.device();
    let first = consume(&mut reader);
    assert!(first > 0.);
    let end = Instant::now();
    h.until(|s| s.phase == Phase::Gap);
    h.until(|s| s.phase == Phase::Playing);
    assert!(end.elapsed() >= Duration::from_millis(285));
    assert!(
        h.outputs.try_recv().is_err(),
        "device reopened between adjacent tracks"
    );
    assert_eq!(consume(&mut reader), first * 2.);
}

#[test]
fn revoking_an_unconfirmed_update_restores_the_still_playable_session() {
    let lab = Lab::new();
    let installed = lab.release("river", 1, 0);
    lab.index(1, vec![installed.clone()]);
    let h = Host::new(&lab.store);
    h.select("river");
    let mut original = h.device();
    let sample = consume(&mut original);
    assert!(sample > 0.);
    h.until(|s| s.playing());

    let update = lab.release("river", 2, 0);
    lab.publish(2, vec![installed.clone(), update.clone()], vec![]);
    h.controller.send(Command::Refresh);
    h.until(|s| s.catalog_sequence == 2);
    h.controller
        .send(Command::Select("river".into(), Target::Update));
    let mut trial = h.device();
    assert_eq!(consume(&mut original), 0.);

    // A new catalog arrives after preparation but before the first callback.
    lab.publish(3, vec![installed], vec![update.manifest.sha256]);
    h.controller.send(Command::Refresh);
    let recovered = h.until(|s| s.catalog_sequence == 3);
    assert_eq!(recovered.problem, Some(Problem::Incompatible));
    assert!(recovered.playing());
    assert_eq!(recovered.current.unwrap().revision, 1);
    assert_eq!(consume(&mut trial), 0.);
    assert_eq!(consume(&mut h.device()), sample);
    assert_eq!(
        Profile::load(&lab.store).unwrap().installed["river"]
            .current
            .revision,
        1
    );
}

#[test]
fn a_delisted_install_stays_selectable_until_revoked() {
    let lab = Lab::new();
    let river = lab.release("river", 1, 0);
    let sun = lab.release("sun", 1, 0);
    lab.index(1, vec![river.clone(), sun.clone()]);
    let h = Host::new(&lab.store);
    let mut devices = vec![];
    for id in ["river", "sun"] {
        h.select(id);
        let mut audio = h.device();
        assert!(consume(&mut audio) > 0.);
        devices.push(audio);
        h.until(|s| s.current.as_ref().is_some_and(|c| c.id == id));
    }
    lab.publish(2, vec![sun.clone()], vec![]);
    h.controller.send(Command::Refresh);
    let s = h.until(|s| s.catalog_sequence == 2);
    let saved = s
        .items
        .iter()
        .find(|it| it.id == "river")
        .expect("installed row");
    assert!(s.offline);
    assert_eq!(saved.play_manifest.as_ref(), Some(&river.manifest.sha256));
    assert!(saved.installed && saved.supported && !saved.update);
    assert_eq!(saved.title, river.title);
    h.controller
        .send(Command::FromCatalog(2, saved.id.clone(), Target::Play));
    let mut delisted = h.device();
    assert!(consume(&mut delisted) > 0.);
    h.until(|s| s.current.as_ref().is_some_and(|c| c.id == "river"));
    h.select("sun");
    let mut other = h.device();
    assert!(consume(&mut other) > 0.);
    h.until(|s| s.current.as_ref().is_some_and(|c| c.id == "sun"));
    let mut future = lab.release("river", 2, 0);
    future.api = 2;
    future.title.en = "Future".into();
    lab.publish(3, vec![sun.clone(), future.clone()], vec![]);
    h.controller.send(Command::Refresh);
    let s = h.until(|s| s.catalog_sequence == 3);
    let saved = s.items.iter().find(|it| it.id == "river").unwrap();
    assert!(saved.installed && saved.supported && !saved.update);
    assert_eq!(saved.play_manifest.as_ref(), Some(&river.manifest.sha256));
    assert_eq!(saved.title, river.title);
    assert_eq!(saved.revision, 1);
    h.controller
        .send(Command::FromCatalog(3, saved.id.clone(), Target::Play));
    let mut audio = h.device();
    assert!(consume(&mut audio) > 0.);
    h.until(|s| s.current.as_ref().is_some_and(|c| c.id == "river"));
    lab.publish(
        4,
        vec![sun.clone(), future],
        vec![river.manifest.sha256.clone()],
    );
    h.controller.send(Command::Refresh);
    let s = h.until(|s| s.catalog_sequence == 4);
    let revoked = s.items.iter().find(|it| it.id == "river").unwrap();
    assert!(!revoked.supported && !revoked.update && revoked.play_manifest.is_none());
    assert!(s.current.is_none());
    lab.publish(5, vec![sun], vec![river.manifest.sha256]);
    h.controller.send(Command::Refresh);
    let s = h.until(|s| s.catalog_sequence == 5);
    assert!(s.current.is_none() && !s.items.iter().any(|it| it.id == "river"));
}

#[test]
fn a_delisted_first_install_cannot_use_another_packs_receipt() {
    use igmp_player::{Error, store::Cancel};
    let lab = Lab::new();
    let first = lab.release("river", 1, 0);
    let other = lab.release("sun", 1, 1);
    let initial = lab.index(1, vec![first.clone(), other]);
    let h = Host::new(&lab.store);
    h.select("river");
    let mut audio = h.device();
    assert!(consume(&mut audio) > 0.);
    h.until(|s| s.playing());
    let profile = Profile::load(&lab.store).unwrap();
    let offer = lab
        .store
        .offer(&initial, &profile, "sun", Target::Play)
        .unwrap();
    let terms = offer.release().terms();
    h.select("sun");
    let ticket = h.until(|s| s.consent.is_some()).consent.unwrap().ticket;
    lab.publish(2, vec![first], vec![]);
    h.controller.send(Command::Refresh);
    let s = h.until(|s| s.catalog_sequence == 2);
    assert!(s.consent.is_none());
    assert_eq!(s.problem, Some(Problem::Changed));
    h.controller.send(Command::Confirm(ticket));
    assert!(matches!(
        offer.prepare(terms.as_deref(), &Cancel::default()),
        Err(Error::Changed)
    ));
    h.controller.send(Command::Language(true));
    assert_eq!(h.until(|s| s.zh).current.unwrap().id, "river");
}

#[test]
fn sleep_expires_even_when_the_render_worker_is_parked() {
    for pause in [true, false] {
        let lab = Lab::new();
        lab.index(1, vec![lab.release("a", 1, 0)]);
        let h = Host::new(&lab.store);
        h.select("a");
        let mut device = h.device();
        let first = consume(&mut device);
        assert!(first > 0.);
        h.until(|s| s.playing());
        if pause {
            h.controller.send(Command::Pause);
            h.until(|s| s.phase == Phase::Paused);
        } else {
            // The fixture plays one second. The first 50 ms were read above.
            for _ in 1..20 {
                std::thread::sleep(Duration::from_millis(12));
                assert!(consume(&mut device) > 0.);
            }
            h.until(|s| s.phase == Phase::Gap);
        }
        h.controller
            .send(Command::Sleep(Duration::from_millis(160)));
        h.until(|s| s.sleep_until.is_some());
        let stopped = h.until(|s| s.phase == Phase::Idle);
        assert!(stopped.sleep_until.is_none() && stopped.current.is_none());
        assert_eq!(stopped.volume, 70);
        assert_eq!(consume(&mut device), 0.);
        h.controller.send(Command::Play);
        let mut resumed = h.device();
        assert_eq!(consume(&mut resumed), first);
        assert!(h.until(|s| s.playing()).sleep_until.is_none());
    }
}

#[test]
fn changing_packs_keeps_the_timer_and_cancelling_it_restores_user_volume() {
    let lab = Lab::new();
    lab.index(1, vec![lab.release("a", 1, 0), lab.release("b", 2, 0)]);
    let h = Host::new(&lab.store);
    h.select("a");
    let mut a = h.device();
    let original = consume(&mut a);
    h.until(|s| s.playing());
    h.controller.send(Command::Sleep(Duration::from_secs(30)));
    let until = h.until(|s| s.sleep_until.is_some()).sleep_until;
    h.select("b");
    let mut b = h.device();
    assert_eq!(consume(&mut b), 2. * original);
    assert_eq!(
        h.until(|s| s.current.as_ref().is_some_and(|p| p.id == "b"))
            .sleep_until,
        until
    );
    h.controller
        .send(Command::Sleep(Duration::from_millis(1000)));
    h.until(|s| s.sleep_until.is_some() && s.sleep_until != until);
    std::thread::sleep(Duration::from_millis(170));
    h.controller.send(Command::Volume(60));
    h.until(|s| s.volume == 60);
    let faded = consume(&mut b);
    h.controller.send(Command::Sleep(Duration::ZERO));
    h.until(|s| s.sleep_until.is_none());
    let restored = consume(&mut b);
    assert!(restored > faded && faded > 0.);
    assert_eq!(Profile::load(&lab.store).unwrap().volume, Some(60));
    h.controller.send(Command::Sleep(Duration::from_secs(30)));
    h.until(|s| s.sleep_until.is_some());
    h.controller.send(Command::Stop);
    assert!(h.until(|s| s.phase == Phase::Idle).sleep_until.is_none());
}
