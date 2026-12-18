//! Install a third module and update only its algorithm in one process.
//! Fixture catalogs are signed separately by the soundscape test tools.
use igmp_player::{
    catalog::{Manifest, Program},
    library::{Profile, Target},
    session::Session,
    store::{Address, Cancel, Config, Store},
};
use std::{fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(std::env::args_os().nth(1).expect("paired fixture output"));
    let temp = tempfile::tempdir()?;
    let origin = temp.path().join("test-library");
    fs::create_dir_all(origin.join("blobs"))?;
    let mut config = Config::new(
        temp.path().join("data"),
        Address::Local(origin.clone()),
        &fs::read_to_string(out.join("public.hex"))?,
    )?;
    config.offline = true;
    let store = Store::new(config)?;
    let c = Cancel::default();
    let mut profile = Profile::load(&store)?;
    let mut keys = vec![];
    let mut initial = None;
    for phase in ["base", "add", "update"] {
        fs::copy(
            out.join(format!("fixture-{phase}.json")),
            origin.join("catalog.json"),
        )?;
        let idx = store.refresh(&c)?;
        let items = idx.catalog().items();
        if phase == "base" {
            keys = items.iter().map(|r| r.id.clone()).collect();
            if keys.len() < 2 {
                return Err("missing base packs".into());
            }
            continue;
        }
        let release = items
            .iter()
            .find(|r| !keys.contains(&r.id))
            .expect("one new pack");
        let id = &release.id;
        let copy = |digest: &str| {
            fs::copy(
                out.join("library/blobs").join(digest),
                origin.join("blobs").join(digest),
            )
        };
        copy(&release.manifest.sha256)?;
        let manifest: Manifest = serde_json::from_slice(&fs::read(
            origin.join("blobs").join(&release.manifest.sha256),
        )?)?;
        let Program::Wasm { file } = &manifest.program else {
            return Err("expected an algorithm".into());
        };
        let mut selection = store.offer(&idx, &profile, id, Target::Play)?;
        if phase == "update" {
            assert_eq!(
                selection.release().revision,
                1,
                "refresh must not install an update"
            );
            selection = store.offer(&idx, &profile, id, Target::Update)?;
            // The new program is not yet on the mirror. A failed update
            // cannot touch the stored version or roll the live algorithm.
            assert!(selection.clone().prepare(None, &c).is_err());
            assert_eq!(Profile::load(&store)?.installed[id].current.revision, 1);
        }
        copy(&file.sha256)?;
        for a in manifest.assets.values() {
            if let igmp_player::catalog::Source::Library { file } = &a.source {
                copy(&file.sha256)?;
            }
        }
        let signature = serde_json::to_vec(&manifest.assets)?;
        let mut s = Session::open(selection.prepare(None, &c)?, 171, 24000, Cancel::default())?;
        let mut samples = Vec::new();
        assert_eq!(s.render(2400, &mut samples)?, 2400);
        let first = s.take_started();
        s.confirm_output(&mut profile)?;
        println!(
            "pid={} revision={} first={first:?} memory={}",
            std::process::id(),
            release.revision,
            s.metrics().memory
        );
        if let Some((original_assets, initial_selection)) = &initial {
            assert_eq!(&signature, original_assets, "audio must be unchanged");
            assert_ne!(
                &first, initial_selection,
                "algorithm should change the first selection"
            );
            let old = store.offer(&idx, &profile, id, Target::Rollback)?;
            let mut back = Session::open(old.prepare(None, &c)?, 171, 24000, Cancel::default())?;
            back.render(2400, &mut samples)?;
            assert_eq!(&back.take_started(), initial_selection);
            back.confirm_output(&mut profile)?;
            assert_eq!(Profile::load(&store)?.installed[id].current.revision, 1);
            println!(
                "rollback=ok unchanged_assets=true external_fetches={}",
                store.stats().external
            );
        } else {
            initial = Some((signature, first));
        }
    }
    Ok(())
}
