mod common;
use common::Lab;
use igmp_player::{
    Error,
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
