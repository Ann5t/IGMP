//! Rehearse a compatible update between two separately retained signed catalogs.
//! All installs, saves and simulated failures stay under a temporary directory.
use igmp_player::{
    library::{Offer, Profile, Target},
    session::Session,
    store::{Address, Cancel, Config, Store},
};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn play(offer: Offer, profile: &mut Profile, initial: bool) -> Result<()> {
    let terms = offer.release().terms();
    assert_eq!(offer.needs_consent(), initial && terms.is_some());
    let package = offer.prepare(
        if initial { terms.as_deref() } else { None },
        &Cancel::default(),
    )?;
    let mut session = Session::open(package, 383, 48000, Cancel::default())?;
    let mut samples = Vec::new();
    for _ in 0..400 {
        match session.idle_frames() {
            Some(0) => {
                session.render(2400, &mut samples)?;
                if samples.iter().any(|v| v.abs() > 0.000001) {
                    session.confirm_output(profile)?;
                    session.save(profile)?;
                    assert_eq!(session.metrics().clipped, 0);
                    return Ok(());
                }
            }
            Some(n) => session.advance_silence(n.min(48000))?,
            None => break,
        }
    }
    Err("no non-silent output".into())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let old = PathBuf::from(args.next().expect("previous paired catalog directory"));
    let new = PathBuf::from(args.next().expect("current paired catalog directory"));
    let key = fs::read_to_string(old.join("public.hex"))?;
    assert_eq!(
        key.trim(),
        fs::read_to_string(new.join("public.hex"))?.trim()
    );
    let data = tempfile::tempdir()?;
    let (origins, roots): (Vec<_>, _) = args.partition(|arg| arg.starts_with("https://"));
    let open = |source: &Path| -> Result<Store> {
        let mut cfg = Config::new(
            data.path().join("data"),
            Address::Local(source.join("library")),
            &key,
        )?;
        cfg.offline = true;
        cfg.origins = origins.clone();
        cfg.object_roots = roots.iter().map(PathBuf::from).collect();
        Ok(Store::new(cfg)?)
    };
    let cancel = Cancel::default();
    let original = open(&old)?;
    let base = original.refresh(&cancel)?;
    let mut profile = Profile::load(&original)?;
    let entries = base.catalog().items();
    assert!(!entries.is_empty());
    for release in &entries {
        play(
            original.offer(&base, &profile, &release.id, Target::Play)?,
            &mut profile,
            true,
        )?;
    }
    let mirror = open(&new)?;
    let missing = open(data.path())?;
    assert_eq!(mirror.cached()?.catalog().sequence, base.catalog().sequence);
    let latest = mirror.refresh(&cancel)?;
    assert!(latest.catalog().sequence > base.catalog().sequence);
    let path = mirror.root().join("profile.json");
    for release in entries {
        let id = &release.id;
        profile = Profile::load(&mirror)?;
        let from = release.revision;
        let current = mirror.offer(&latest, &profile, id, Target::Play)?;
        assert_eq!(current.release().revision, from);
        let before = fs::read(&path)?;
        let update = missing.offer(&missing.cached()?, &profile, id, Target::Update)?;
        let to = update.release().revision;
        assert!(to > from && !update.needs_consent());
        assert!(update.prepare(None, &cancel).is_err());
        assert_eq!(fs::read(&path)?, before);
        play(
            missing.offer(&missing.cached()?, &profile, id, Target::Play)?,
            &mut profile,
            false,
        )?;
        let slot = profile.installed[id].current.clone();
        if slot.save_version != 0 {
            assert!(slot.state.is_some());
        }
        play(
            mirror.offer(&latest, &profile, id, Target::Update)?,
            &mut profile,
            false,
        )?;
        profile = Profile::load(&mirror)?;
        let installed = &profile.installed[id];
        assert_eq!(installed.current.revision, to);
        assert_eq!(
            serde_json::to_vec(installed.previous.as_ref().unwrap())?,
            serde_json::to_vec(&slot)?
        );
        play(
            missing.offer(&missing.cached()?, &profile, id, Target::Rollback)?,
            &mut profile,
            false,
        )?;
        let loaded = Profile::load(&mirror)?;
        let installed = &loaded.installed[id];
        assert_eq!(installed.current.revision, from);
        assert_eq!(installed.previous.as_ref().unwrap().revision, to);
        assert_eq!(installed.current.settings, slot.settings);
        assert_eq!(installed.current.state.is_some(), slot.state.is_some());
        println!(
            "{id} r{from} -> missing mirror -> r{from} -> r{to} -> offline rollback r{from} save_v{}",
            slot.save_version
        );
    }
    for store in [&original, &mirror, &missing] {
        assert_eq!(store.stats().external, 0);
    }
    Ok(())
}
