//! Validate a local migration in a new staging tree. Never reads audio,
//! executes a pack, sets consent, or overwrites a live user profile.
use igmp_player::{
    library::{Profile, Target},
    store::{Address, Cancel, Config, Store},
};
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let paths: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [input, library, staging] = paths.as_slice() else {
        return Err("usage: seed preferences.json paired-directory empty-staging-directory".into());
    };
    if input.metadata()?.len() > 4 * 1024 * 1024 {
        return Err("preferences too large".into());
    }
    let imported: Profile = serde_json::from_slice(&fs::read(input)?)?;
    if !imported.installed.is_empty()
        || imported.pending.is_empty()
        || imported.effects.is_some_and(|v| v > 100)
        || imported.volume.is_some_and(|v| v > 100)
    {
        return Err("only pending imports and valid global preferences are accepted".into());
    }
    fs::create_dir(staging)?;
    let mut cfg = Config::new(
        staging.to_owned(),
        Address::Local(library.join("library")),
        &fs::read_to_string(library.join("public.hex"))?,
    )?;
    cfg.offline = true;
    let store = Store::new(cfg)?;
    let index = store.refresh(&Cancel::default())?;
    imported.save(&store)?;
    let checked = Profile::load(&store)?;
    if serde_json::to_vec(&checked)? != serde_json::to_vec(&imported)? {
        return Err("saved preferences failed readback".into());
    }
    for id in checked.pending.keys() {
        let offer = store.offer(&index, &checked, id, Target::Play)?;
        if offer.needs_consent() != offer.release().notice.is_some() {
            return Err("import cannot confirm a notice".into());
        }
    }
    if store.stats().external != 0 || store.stats().library != 1 {
        return Err("expected only a library index".into());
    }
    let key = store
        .root()
        .file_name()
        .ok_or("library key")?
        .to_str()
        .ok_or("key encoding")?;
    println!("{key}");
    Ok(())
}
