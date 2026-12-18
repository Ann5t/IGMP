//! Verify a catalog and resolve metadata in a private, offline test directory.
use igmp_player::{
    Error,
    library::{Profile, Target},
    store::{Address, Cancel, Config, Store},
};
use std::{fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .expect("path to paired build output"),
    );
    let data = tempfile::tempdir()?;
    let mut cfg = Config::new(
        data.path().into(),
        Address::Local(root.join("library")),
        &fs::read_to_string(root.join("public.hex"))?,
    )?;
    cfg.offline = true;
    cfg.origins = std::env::args().skip(2).collect();
    let store = Store::new(cfg)?;
    let cancel = Cancel::default();
    let index = store.refresh(&cancel)?;
    let profile = Profile::load(&store)?;
    assert_eq!(store.stats().library, 1);
    for r in index.catalog().items() {
        let offer = store.offer(&index, &profile, &r.id, Target::Play)?;
        if offer.needs_consent() {
            let before = store.stats();
            assert!(matches!(
                offer.clone().prepare(None, &cancel),
                Err(Error::Consent)
            ));
            assert_eq!(before.library, store.stats().library);
        }
        // Dry run against the local signed fixture only, no global consent saved.
        let package = offer.prepare(r.terms().as_deref(), &cancel)?;
        println!(
            "{} @{} assets={} controls={} transfers={} external={}",
            r.id,
            r.revision,
            package.manifest().assets.len(),
            package.settings().len(),
            store.stats().library,
            store.stats().external
        );
    }
    assert_eq!(store.stats().external, 0);
    assert!(Profile::load(&store)?.active.is_none());
    assert_eq!(store.cached()?.catalog(), index.catalog());
    Ok(())
}
