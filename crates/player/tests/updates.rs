mod common;
use common::Lab;
use igmp_player::{
    Error,
    catalog::{Release, hash},
    library::{InitialState, Profile, Target},
    session::Session,
    store::Cancel,
};
use std::fs;

#[test]
fn importing_a_previous_profile_cannot_bypass_consent_or_fake_an_installation() {
    let lab = Lab::new();
    let r = lab.release("one", 1, 1);
    let idx = lab.index(1, vec![r.clone(), lab.release("two", 2, 0)]);
    let mut profile = Profile {
        active: Some("one".to_owned()),
        ..Profile::default()
    };
    profile
        .pending
        .insert("one".to_owned(), InitialState::default());
    profile
        .pending
        .insert("two".to_owned(), InitialState::default());
    profile.save(&lab.store).unwrap();
    let mut p = Profile::load(&lab.store).unwrap();
    let offer = lab.store.offer(&idx, &p, "one", Target::Play).unwrap();
    assert!(offer.needs_consent() && p.installed.is_empty());
    assert!(matches!(
        offer.clone().prepare(None, &Cancel::default()),
        Err(Error::Consent)
    ));
    let pack = offer
        .prepare(r.terms().as_deref(), &Cancel::default())
        .unwrap();
    let mut session = Session::open(pack, 4, 24000, Cancel::default()).unwrap();
    assert_eq!(Profile::load(&lab.store).unwrap().pending.len(), 2);
    session.render(100, &mut vec![]).unwrap();
    session.confirm_output(&mut p).unwrap();
    let after = Profile::load(&lab.store).unwrap();
    assert!(after.installed.contains_key("one"));
    assert!(!after.pending.contains_key("one") && after.pending.contains_key("two"));
    let mut invalid = serde_json::to_value(&after).unwrap();
    invalid["pending"]["two"]["consent"] = serde_json::json!(r.terms());
    assert!(serde_json::from_value::<Profile>(invalid).is_err());
}

#[test]
fn a_config_only_pack_sleeps_for_twenty_minutes_in_one_step() {
    let lab = Lab::new();
    let idx = lab.index(1, vec![lab.release("quiet", 1, 0)]);
    let mut profile = Profile::default();
    let offer = lab
        .store
        .offer(&idx, &profile, "quiet", Target::Play)
        .unwrap();
    let package = offer.prepare(None, &Cancel::default()).unwrap();
    let mut s = Session::open(package, 17, 24000, Cancel::default()).unwrap();
    assert_eq!(s.metrics().memory, 0);
    let mut block = vec![];
    assert_eq!(s.render(24000, &mut block).unwrap(), 24000);
    s.confirm_output(&mut profile).unwrap();
    assert_eq!(s.render(2400, &mut block).unwrap(), 0);
    assert_eq!(s.idle_frames(), Some(28800000));
    assert!(s.advance_silence(28800001).is_err());
    s.advance_silence(28800000).unwrap();
    assert_eq!(s.metrics().wakeups, 1);
    assert_eq!(s.render(2400, &mut block).unwrap(), 2400);
    assert_eq!(s.elapsed_ms(), 1201100);
}

#[test]
fn terms_block_before_fetch_and_refresh_never_switches_an_installation() {
    let lab = Lab::new();
    let v1 = lab.release("guided", 1, 1);
    let idx = lab.index(1, vec![lab.release("other", 1, 0), v1.clone()]);
    let mut profile = Profile::default();
    let choose = lab
        .store
        .offer(&idx, &profile, "guided", Target::Play)
        .unwrap();
    assert!(choose.needs_consent());
    assert!(matches!(
        choose.clone().prepare(None, &Cancel::default()),
        Err(Error::Consent)
    ));
    assert!(matches!(
        choose.clone().prepare(Some("wrong"), &Cancel::default()),
        Err(Error::Consent)
    ));
    assert_eq!(lab.store.stats().library, 1);
    let p = choose
        .prepare(v1.terms().as_deref(), &Cancel::default())
        .unwrap();
    let mut old = Session::open(p, 11, 24000, Cancel::default()).unwrap();
    assert!(old.confirm_output(&mut profile).is_err());
    let mut block = vec![];
    old.render(2400, &mut block).unwrap();
    let level = block[0];
    old.confirm_output(&mut profile).unwrap();
    let v2 = lab.release("guided", 2, 2);
    let fresh = lab.index(2, vec![v2.clone()]);
    let current = lab
        .store
        .offer(&fresh, &profile, "guided", Target::Play)
        .unwrap();
    assert_eq!(current.release(), &v1);
    assert!(!current.needs_consent());
    let update = lab
        .store
        .offer(&fresh, &profile, "guided", Target::Update)
        .unwrap();
    assert!(update.needs_consent());
    fs::write(lab.location(&v2.manifest), b"broken").unwrap();
    assert!(matches!(
        update
            .clone()
            .prepare(v2.terms().as_deref(), &Cancel::default()),
        Err(Error::Integrity)
    ));
    old.render(2400, &mut block).unwrap();
    assert_eq!(block[0], level);
    let _ = lab.release("guided", 2, 2);
    let p = update
        .prepare(v2.terms().as_deref(), &Cancel::default())
        .unwrap();
    let cancel = Cancel::default();
    let mut trial = Session::open(p.clone(), 12, 24000, cancel.clone()).unwrap();
    trial.render(2400, &mut block).unwrap();
    assert_eq!(block[0], level * 2.);
    cancel.cancel();
    assert!(matches!(
        trial.confirm_output(&mut profile),
        Err(Error::Cancelled)
    ));
    assert_eq!(
        Profile::load(&lab.store).unwrap().installed["guided"]
            .current
            .revision,
        1
    );
    let mut new = Session::open(p, 12, 24000, Cancel::default()).unwrap();
    new.render(2400, &mut block).unwrap();
    new.confirm_output(&mut profile).unwrap();
    assert_eq!(profile.installed["guided"].current.revision, 2);
    let rollback = lab
        .store
        .offer(&fresh, &profile, "guided", Target::Rollback)
        .unwrap();
    assert_eq!(rollback.release().revision, 1);
    let saved = rollback.prepare(None, &Cancel::default()).unwrap();
    let mut restored = Session::open(saved, 11, 24000, Cancel::default()).unwrap();
    restored.render(2400, &mut block).unwrap();
    assert_eq!(block[0], level);
    restored.confirm_output(&mut profile).unwrap();
    assert_eq!(profile.installed["guided"].current.revision, 1);
    lab.publish(3, vec![v2], vec![v1.manifest.sha256]);
    let rev = lab.store.refresh(&Cancel::default()).unwrap();
    assert!(matches!(
        lab.store.offer(&rev, &profile, "guided", Target::Play),
        Err(Error::Incompatible)
    ));
}

#[test]
fn a_retired_revision_cannot_change_when_relisted_even_without_an_install() {
    let lab = Lab::new();
    let old = lab.release("island", 1, 0);
    lab.index(1, vec![old.clone()]);
    lab.index(2, vec![]);
    lab.index(3, vec![lab.release("river", 1, 0)]);
    let mut other = old.clone();
    other.notice = lab.release("island", 1, 2).notice;
    lab.publish(4, vec![other], vec![]);
    assert!(matches!(
        lab.store.refresh(&Cancel::default()),
        Err(Error::Integrity)
    ));
    assert_eq!(lab.store.cached().unwrap().catalog().sequence, 3);
    lab.index(4, vec![old, lab.release("island", 2, 1)]);
}

fn save_river_receipt(lab: &Lab, releases: Vec<Release>) {
    let first = lab.index(1, releases);
    lab.store
        .offer(&first, &Profile::default(), "river", Target::Play)
        .unwrap()
        .prepare(None, &Cancel::default())
        .unwrap();
}

#[test]
fn the_first_refresh_after_upgrade_compares_preexisting_signed_receipts() {
    let lab = Lab::new();
    let mut old = lab.release("river", 1, 0);
    save_river_receipt(&lab, vec![old.clone()]);
    lab.index(2, vec![]);
    // Simulate upgrading a pre-ledger installation after a delisting.
    fs::remove_file(lab.store.root().join("revisions.json")).unwrap();
    old.title.en.push('!');
    lab.publish(3, vec![old], vec![]);
    assert!(matches!(
        lab.store.refresh(&Cancel::default()),
        Err(Error::Integrity)
    ));
    assert_eq!(lab.store.cached().unwrap().catalog().sequence, 2);
}

#[test]
fn upgrade_retries_an_unreadable_receipt_before_recording_history() {
    let lab = Lab::new();
    let mut old = lab.release("river", 1, 0);
    save_river_receipt(&lab, vec![old.clone()]);
    let saved = fs::read(lab.store.root().join("catalog.json")).unwrap();
    lab.index(2, vec![]);
    let ledger = lab.store.root().join("revisions.json");
    fs::remove_file(&ledger).unwrap();
    let receipts = lab.store.root().join("receipts");
    let receipt = receipts.join(hash(&saved));
    // A directory at the receipt path causes a read error even when running as root.
    fs::remove_file(&receipt).unwrap();
    fs::create_dir(&receipt).unwrap();
    lab.publish(3, vec![lab.release("lake", 1, 0)], vec![]);
    let cancel = Cancel::default();
    assert!(matches!(lab.store.refresh(&cancel), Err(Error::Io(_))));
    assert!(!ledger.exists());
    assert_eq!(lab.store.cached().unwrap().catalog().sequence, 2);

    fs::remove_dir(&receipt).unwrap();
    fs::write(&receipt, saved).unwrap();
    fs::create_dir(receipts.join(".igmp-1-1.part")).unwrap();
    let foreign = Lab::new();
    foreign.publish(1, vec![foreign.release("lake", 1, 1)], vec![]);
    let untrusted = fs::read(foreign.temp.path().join("origin/catalog.json")).unwrap();
    fs::write(receipts.join(hash(&untrusted)), untrusted).unwrap();
    lab.store.refresh(&cancel).unwrap();
    assert!(ledger.exists());
    old.title.en.push('!');
    lab.publish(4, vec![old], vec![]);
    assert!(matches!(lab.store.refresh(&cancel), Err(Error::Integrity)));
}

#[test]
fn upgrade_quarantines_conflicting_signed_history_without_blocking_revocations() {
    let lab = Lab::new();
    let old = lab.release("river", 1, 0);
    let mut other = lab.release("lake", 1, 0);
    save_river_receipt(&lab, vec![old.clone(), other.clone()]);
    let cancel = Cancel::default();
    // Simulate a pre-ledger cache that relisted a changed revision after a gap.
    let mut changed = old.clone();
    changed.title.en.push('!');
    lab.publish(3, vec![changed.clone()], vec![]);
    let cached = lab.store.root().join("catalog.json");
    let legacy = fs::read(lab.temp.path().join("origin/catalog.json")).unwrap();
    fs::write(&cached, &legacy).unwrap();
    fs::remove_file(lab.store.root().join("revisions.json")).unwrap();
    lab.publish(4, vec![old.clone()], vec![]);
    assert!(matches!(lab.store.refresh(&cancel), Err(Error::Integrity)));
    let revoked = vec![old.manifest.sha256.clone()];
    lab.publish(4, vec![lab.release("river", 2, 0)], revoked.clone());
    lab.store.refresh(&cancel).unwrap();
    // Simulate interruption after writing the ledger but before replacing the cache.
    fs::write(&cached, legacy).unwrap();
    lab.store.refresh(&cancel).unwrap();
    lab.publish(5, vec![], vec![]);
    assert!(matches!(lab.store.refresh(&cancel), Err(Error::Integrity)));
    other.title.en.push('!');
    for replay in [old, changed, other] {
        lab.publish(5, vec![replay], revoked.clone());
        assert!(matches!(lab.store.refresh(&cancel), Err(Error::Integrity)));
    }
    lab.publish(5, vec![], revoked);
    lab.store.refresh(&cancel).unwrap();
}

#[test]
fn refuse_replays_signature_changes_and_content_substitution() {
    let lab = Lab::new();
    let v1 = lab.release("quiet", 1, 0);
    let i = lab.index(2, vec![v1.clone()]);
    let mut tampered = v1.clone();
    tampered.title.en.push('!');
    for (n, r) in [(1, v1), (3, tampered)] {
        lab.publish(n, vec![r], vec![]);
        assert!(matches!(
            lab.store.refresh(&Cancel::default()),
            Err(Error::Integrity)
        ));
    }
    fs::write(lab.temp.path().join("origin/catalog.json"), b"not signed").unwrap();
    assert!(lab.store.refresh(&Cancel::default()).is_err());
    assert_eq!(i.catalog(), lab.store.cached().unwrap().catalog());
}

#[test]
fn v1_folder_sources_cannot_silently_accept_paths() {
    use igmp_player::catalog::Source;
    assert!(matches!(
        serde_json::from_str::<Source>(r#"{"type":"folder"}"#),
        Ok(Source::Folder)
    ));
    assert!(serde_json::from_str::<Source>(r#"{"type":"folder","path":"outside"}"#).is_err());
}

/// An independent, hand-written ABI-1 guest and schema-1 catalog. A changed
/// publisher cannot silently regenerate both sides of this compatibility test.
#[test]
fn old_wire_pack_still_renders_when_newer_releases_need_unknown_features_or_api() {
    use igmp_player::catalog::CAPABILITIES;
    use serde_json::json;

    for feature in [
        "playlist-1",
        "wasm-1",
        "motion-1",
        "bed-1",
        "loops-1",
        "frames-1",
        "art-1",
        "attribution-1",
        "imports-1",
        "objects-1",
    ] {
        assert!(
            CAPABILITIES.contains(&feature),
            "removed API-1 capability {feature}"
        );
    }
    let reply=br#"{"batches":[{"at_frame":0,"actions":[{"op":"play","lane":"tone","choices":[{"asset":"test","gain":1.0}],"mode":"track","bus":"music","offset_frames":0,"fade_frames":0,"speed":1.0,"balance":[1.0,1.0]}]}]}"#;
    let data = reply
        .iter()
        .map(|c| format!("\\{c:02x}"))
        .collect::<String>();
    let span = (16_u64 << 32) | reply.len() as u64;
    let legacy = wat::parse_str(format!(
        r#"(module
        (memory (export "memory") 1)
        (data (i32.const 16) "{data}")
        (func (export "igmp_input") (param i32) (result i32) i32.const 4096)
        (func (export "igmp_step") (result i64)
            i32.const 4096 i32.load8_u i32.const 123 i32.ne if unreachable end
            i64.const {span}))"#
    ))
    .unwrap();
    let lab = Lab::new();
    let module = lab.blob(&legacy);
    let audio = lab.blob(&1024_i16.to_le_bytes().repeat(2048));
    let manifest = lab.blob(
        &serde_json::to_vec(&json!({
            "id":"classic","revision":1,"save_version":0,
            "program":{"type":"wasm","file":{"sha256":module.sha256,"size":module.size}},
            "assets":{"test":{"format":"pcm","source":{"type":"library",
                "file":{"sha256":audio.sha256,"size":audio.size}}}},
            "next":{"en":"Next","zh":"下一首"}
        }))
        .unwrap(),
    );
    let old = json!({"id":"classic","revision":1,"api":1,"required":["wasm-1","frames-1"],
        "optional":["future-visual-2"],"title":{"en":"Classic","zh":"经典"},
        "manifest":{"sha256":manifest.sha256,"size":manifest.size},"download_bytes":audio.size});
    let mut needs_newer = old.clone();
    needs_newer["revision"] = 2.into();
    needs_newer["required"] = json!(["future-audio-2"]);
    needs_newer["manifest"]["sha256"] = "a".repeat(64).into();
    let mut next_api = old.clone();
    next_api["revision"] = 3.into();
    next_api["api"] = 2.into();
    next_api["manifest"]["sha256"] = "b".repeat(64).into();
    lab.publish_body(
        json!({"schema":1,"sequence":1,"releases":[next_api,old,needs_newer]}).to_string(),
    );
    let cancel = Cancel::default();
    let index = lab.store.refresh(&cancel).unwrap();
    let offer = lab
        .store
        .offer(&index, &Profile::default(), "classic", Target::Play)
        .unwrap();
    assert_eq!(offer.release().revision, 1);
    let package = offer.prepare(None, &cancel).unwrap();
    let mut session = Session::open(package, 42, 48000, cancel).unwrap();
    let mut samples = Vec::new();
    assert_eq!(session.render(480, &mut samples).unwrap(), 480);
    assert_eq!(samples.len(), 960);
    assert!(samples.iter().all(|v| v.is_finite() && *v > 0.));
    assert_eq!(lab.store.stats().library, 4);
}

#[test]
fn delisting_prevents_a_late_first_commit_but_keeps_an_installed_slot_playable() {
    let lab = Lab::new();
    let before = lab.index(
        1,
        vec![lab.release("river", 1, 0), lab.release("lake", 1, 0)],
    );
    let mut profile = Profile::default();
    let render = |index, profile: &Profile, id| {
        let pack = lab
            .store
            .offer(index, profile, id, Target::Play)
            .unwrap()
            .prepare(None, &Cancel::default())
            .unwrap();
        let mut session = Session::open(pack, 1, 24000, Cancel::default()).unwrap();
        let mut frames = Vec::new();
        session.render(2400, &mut frames).unwrap();
        assert!(frames[0] > 0.);
        session
    };
    render(&before, &profile, "river")
        .confirm_output(&mut profile)
        .unwrap();
    let mut unconfirmed = render(&before, &profile, "lake");
    let saved = fs::read(lab.store.root().join("profile.json")).unwrap();
    let after = lab.index(2, vec![lab.release("sun", 1, 0)]);
    assert!(matches!(
        unconfirmed.confirm_output(&mut profile),
        Err(Error::Changed)
    ));
    assert_eq!(
        fs::read(lab.store.root().join("profile.json")).unwrap(),
        saved
    );
    assert!(!profile.installed.contains_key("lake"));
    render(&after, &profile, "river")
        .confirm_output(&mut profile)
        .unwrap();
    assert_eq!(profile.active.as_deref(), Some("river"));
}
